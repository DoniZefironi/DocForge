use docforge_core::{DocForgeError, Result};
use docforge_tools::{run_external_command, ExternalToolKind, ToolRegistry};
use lopdf::{dictionary, Document, Object, ObjectId, StringFormat};
use md5::{Digest, Md5};
use std::path::Path;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const PAD_BYTES: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// Устанавливает пароль на PDF. При наличии `qpdf` использует AES-256, иначе встроенный RC4-128 (PDF V=2, R=3).
pub async fn encrypt_pdf(
    input: &Path,
    output: &Path,
    user_password: &str,
    owner_password: Option<&str>,
    tools: &ToolRegistry,
) -> Result<String> {
    if user_password.is_empty() {
        return Err(DocForgeError::InvalidArgument(
            "Пароль пользователя не может быть пустым".into(),
        ));
    }
    let owner = owner_password
        .filter(|s| !s.is_empty())
        .unwrap_or(user_password);

    if let Some(qpdf_path) = tools.detect(ExternalToolKind::Qpdf).path {
        let args = vec![
            "--encrypt".to_string(),
            user_password.to_string(),
            owner.to_string(),
            "256".to_string(),
            "--".to_string(),
            input.to_string_lossy().into_owned(),
            output.to_string_lossy().into_owned(),
        ];
        run_external_command(
            "qpdf",
            &qpdf_path,
            &args,
            Duration::from_secs(60),
            CancellationToken::new(),
        )
        .await?;
        return Ok("AES-256 (qpdf)".to_string());
    }

    encrypt_pdf_native_rc4_128(input, output, user_password, owner)?;
    Ok("RC4-128 (встроенный MIT)".to_string())
}

/// Снимает пароль с PDF. При наличии `qpdf` расшифровывает любые схемы (включая AES-256), иначе использует встроенный `lopdf`.
pub async fn decrypt_pdf(
    input: &Path,
    output: &Path,
    password: &str,
    tools: &ToolRegistry,
) -> Result<()> {
    if let Some(qpdf_path) = tools.detect(ExternalToolKind::Qpdf).path {
        let args = vec![
            format!("--password={password}"),
            "--decrypt".to_string(),
            input.to_string_lossy().into_owned(),
            output.to_string_lossy().into_owned(),
        ];
        run_external_command(
            "qpdf",
            &qpdf_path,
            &args,
            Duration::from_secs(60),
            CancellationToken::new(),
        )
        .await?;
        return Ok(());
    }

    decrypt_pdf_native(input, output, password)
}

pub fn encrypt_pdf_native_rc4_128(
    input: &Path,
    output: &Path,
    user_password: &str,
    owner_password: &str,
) -> Result<()> {
    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;

    if doc.is_encrypted() {
        return Err(DocForgeError::PdfEngine(
            "Документ уже защищён паролем. Сначала снимите текущий пароль.".into(),
        ));
    }

    let id0 = *Uuid::new_v4().as_bytes();
    let permissions: i32 = -3904; // Стандартные разрешения для R=3 (печать, копирование и т.д.)

    let padded_user = pad_password(user_password.as_bytes());
    let padded_owner = pad_password(owner_password.as_bytes());

    // Algorithm 3.3: Owner password (/O)
    let mut owner_hash = Md5::digest(padded_owner).to_vec();
    for _ in 0..50 {
        owner_hash = Md5::digest(&owner_hash[..16]).to_vec();
    }
    let owner_key = &owner_hash[..16];
    let mut o_entry = rc4_apply(owner_key, &padded_user);
    for i in 1u8..=19 {
        let derived: Vec<u8> = owner_key.iter().map(|b| b ^ i).collect();
        o_entry = rc4_apply(&derived, &o_entry);
    }

    // Algorithm 3.2: File encryption key (16 bytes)
    let mut hasher = Md5::new();
    hasher.update(padded_user);
    hasher.update(&o_entry);
    hasher.update((permissions as u32).to_le_bytes());
    hasher.update(id0);
    let mut enc_key = hasher.finalize().to_vec();
    for _ in 0..50 {
        enc_key = Md5::digest(&enc_key[..16]).to_vec();
    }
    let enc_key_16 = &enc_key[..16];

    // Algorithm 3.5: User password (/U)
    let mut u_hasher = Md5::new();
    u_hasher.update(PAD_BYTES);
    u_hasher.update(id0);
    let mut u_entry = rc4_apply(enc_key_16, &u_hasher.finalize());
    for i in 1u8..=19 {
        let derived: Vec<u8> = enc_key_16.iter().map(|b| b ^ i).collect();
        u_entry = rc4_apply(&derived, &u_entry);
    }
    u_entry.extend_from_slice(&[0u8; 16]);

    // Algorithm 3.1: Шифруем все строки и потоки документа
    let object_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for obj_id in object_ids {
        let obj_key = derive_object_key(enc_key_16, obj_id);
        if let Some(obj) = doc.objects.get_mut(&obj_id) {
            encrypt_object_recursive(obj, &obj_key);
        }
    }

    let encrypt_id = doc.add_object(dictionary! {
        "Filter" => "Standard",
        "V" => 4,
        "R" => 4,
        "Length" => 128,
        "P" => permissions as i64,
        "O" => Object::String(o_entry, StringFormat::Hexadecimal),
        "U" => Object::String(u_entry, StringFormat::Hexadecimal),
        "CF" => dictionary! {
            "StdCF" => dictionary! {
                "Type" => "CryptFilter",
                "CFM" => "V2",
                "AuthEvent" => "DocOpen",
                "Length" => 16,
            },
        },
        "StmF" => "StdCF",
        "StrF" => "StdCF",
    });

    doc.trailer.set("Encrypt", encrypt_id);
    doc.trailer.set(
        "ID",
        Object::Array(vec![
            Object::String(id0.to_vec(), StringFormat::Hexadecimal),
            Object::String(id0.to_vec(), StringFormat::Hexadecimal),
        ]),
    );

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить зашифрованный PDF: {e}")))?;
    Ok(())
}

pub fn decrypt_pdf_native(input: &Path, output: &Path, password: &str) -> Result<()> {
    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;

    if !doc.is_encrypted() {
        std::fs::copy(input, output)?;
        return Ok(());
    }

    doc.decrypt(password)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось снять пароль (неверный пароль или неподдерживаемая схема без qpdf): {e}")))?;

    if let Ok(enc_ref) = doc.trailer.get(b"Encrypt").and_then(Object::as_reference) {
        doc.objects.remove(&enc_ref);
    }
    doc.trailer.remove(b"Encrypt");

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить расшифрованный PDF: {e}")))?;
    Ok(())
}

fn pad_password(pw: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    let len = pw.len().min(32);
    out[..len].copy_from_slice(&pw[..len]);
    if len < 32 {
        out[len..].copy_from_slice(&PAD_BYTES[..32 - len]);
    }
    out
}

fn derive_object_key(file_key: &[u8], obj_id: ObjectId) -> [u8; 16] {
    let mut hasher = Md5::new();
    hasher.update(file_key);
    hasher.update(&obj_id.0.to_le_bytes()[..3]);
    hasher.update(&obj_id.1.to_le_bytes()[..2]);
    let digest = hasher.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

fn encrypt_object_recursive(obj: &mut Object, key: &[u8]) {
    match obj {
        Object::String(ref mut bytes, _) => {
            *bytes = rc4_apply(key, bytes);
        }
        Object::Stream(ref mut stream) => {
            stream.content = rc4_apply(key, &stream.content);
            for (_, val) in stream.dict.iter_mut() {
                encrypt_object_recursive(val, key);
            }
        }
        Object::Dictionary(ref mut dict) => {
            for (_, val) in dict.iter_mut() {
                encrypt_object_recursive(val, key);
            }
        }
        Object::Array(ref mut arr) => {
            for item in arr.iter_mut() {
                encrypt_object_recursive(item, key);
            }
        }
        _ => {}
    }
}

fn rc4_apply(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s = [0u8; 256];
    for (i, slot) in s.iter_mut().enumerate() {
        *slot = i as u8;
    }
    let mut j: u8 = 0;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }

    let mut out = Vec::with_capacity(data.len());
    let (mut i, mut j) = (0u8, 0u8);
    for &byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        let k = s[s[i as usize].wrapping_add(s[j as usize]) as usize];
        out.push(byte ^ k);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PdfEngine;

    #[test]
    fn encrypts_and_decrypts_pdf_roundtrip_natively() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain.pdf");
        let locked = dir.path().join("locked.pdf");
        let unlocked = dir.path().join("unlocked.pdf");

        PdfEngine::generate_benchmark_pdf(&plain, 2).unwrap();
        encrypt_pdf_native_rc4_128(&plain, &locked, "secret123", "owner456").unwrap();

        let loaded_locked = Document::load(&locked).unwrap();
        assert!(loaded_locked.is_encrypted());
        // Неверный пароль должен отклоняться
        assert!(decrypt_pdf_native(&locked, &unlocked, "wrong").is_err());

        // Верный пароль снимает защиту
        decrypt_pdf_native(&locked, &unlocked, "secret123").unwrap();
        let loaded_unlocked = Document::load(&unlocked).unwrap();
        assert!(!loaded_unlocked.is_encrypted());
        assert_eq!(loaded_unlocked.get_pages().len(), 2);
    }
}

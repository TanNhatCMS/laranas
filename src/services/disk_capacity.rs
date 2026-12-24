//! Dung luong that cua o dia S3 va WebDAV lay tu API cua nha cung cap.
//!
//! - MinIO / RustFS: Admin API `GET /{minio|rustfs}/admin/v3/info`, ky SigV4
//!   bang khoa S3 cua o dia (khoa phai co quyen admin). Cong dung luong tung o
//!   cua cac may chu, nhan ty le du lieu/(du lieu + parity) de ra dung luong dung duoc.
//! - Cloudflare R2: GraphQL Analytics `r2StorageAdaptiveGroups`, chi cho biet
//!   dung luong da dung (R2 khong co gioi han dung luong). Can Account ID va API token.
//! - WebDAV: thuoc tinh quota cua RFC 4331 (`webdav_disk::capacity`), neu may chu co tra ve.
//! - Cac loai khac (Amazon S3, S3 Compatible, iDrive e2) khong co API dung luong.
//!
//! Loi mang hoac sai quyen chi ghi log va tra `None`: o dia van dung duoc, chi khong co so lieu.
use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::models::StorageDisk;
use crate::services::disk_registry::{DiskConfig, Secret, decrypt_secret};
use crate::services::webdav_disk;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProviderSpace {
    pub total: Option<u64>,
    pub used: Option<u64>,
    pub free: Option<u64>,
}

/// Dung luong tu nha cung cap; `None` khi o dia khong co API hoac goi that bai.
pub async fn fetch(disk: &StorageDisk) -> Option<ProviderSpace> {
    let provider = disk.provider.as_deref()?;
    let result = match provider {
        "minio" => fetch_admin_info(disk, "minio").await,
        "rustfs" => fetch_admin_info(disk, "rustfs").await,
        "r2" => fetch_r2(disk).await,
        "webdav" => fetch_webdav(disk).await,
        _ => return None,
    };
    match result {
        Ok(space) => space,
        Err(error) => {
            tracing::warn!(%error, disk_id = disk.id, provider, "provider capacity unavailable");
            None
        }
    }
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// Chu ky SigV4 (hex) cua mot request. `headers` phai viet thuong va da sap xep.
#[allow(clippy::too_many_arguments)]
pub fn signature(
    method: &str,
    path: &str,
    query: &str,
    headers: &[(&str, &str)],
    payload_hash: &str,
    region: &str,
    service: &str,
    secret_key: &str,
    amz_date: &str,
) -> String {
    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed_headers = headers.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(";");
    let canonical = format!("{method}\n{path}\n{query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
    let day = &amz_date[..8];
    let scope = format!("{day}/{region}/{service}/aws4_request");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        sha256_hex(canonical.as_bytes())
    );
    let k_date = hmac_sha256(format!("AWS4{secret_key}").as_bytes(), day.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    hex::encode(hmac_sha256(&k_signing, to_sign.as_bytes()))
}

/// Tach `endpoint` thanh `(scheme://host[:port], tien to duong dan)`.
fn split_endpoint(endpoint: &str) -> Option<(String, String, String)> {
    let (scheme, rest) = endpoint.trim().split_once("://")?;
    let (host, base) = match rest.split_once('/') {
        Some((host, base)) => (host, format!("/{}", base.trim_end_matches('/'))),
        None => (rest, String::new()),
    };
    let base = if base == "/" { String::new() } else { base };
    (!host.is_empty()).then(|| (scheme.to_string(), host.to_string(), base))
}

async fn fetch_admin_info(disk: &StorageDisk, api: &str) -> laravel::Result<Option<ProviderSpace>> {
    let DiskConfig::S3(s3) = DiskConfig::from_json(&disk.driver, &disk.config).map_err(laravel_error)? else {
        return Ok(None);
    };
    let Some(endpoint) = s3.endpoint.as_deref() else {
        return Ok(None);
    };
    let Some((access, secret)) = s3.credentials(decrypt_secret).map_err(laravel_error)? else {
        return Ok(None);
    };
    let Some((scheme, host, base)) = split_endpoint(endpoint) else {
        return Ok(None);
    };
    let path = format!("{base}/{api}/admin/v3/info");
    let amz_date = amz_date(unix_now());
    let payload_hash = sha256_hex(b"");
    let headers = [
        ("host", host.as_str()),
        ("x-amz-content-sha256", payload_hash.as_str()),
        ("x-amz-date", amz_date.as_str()),
    ];
    let sig = signature(
        "GET",
        &path,
        "",
        &headers,
        &payload_hash,
        &s3.region,
        "s3",
        &secret,
        &amz_date,
    );
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={access}/{}/{}/s3/aws4_request, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature={sig}",
        &amz_date[..8],
        s3.region
    );
    let response = client::get(format!("{scheme}://{host}{path}"))
        .header("x-amz-date", &amz_date)
        .header("x-amz-content-sha256", &payload_hash)
        .header("authorization", authorization)
        .timeout(5.seconds())
        .await?;
    if !response.successful() {
        return Err(laravel::Error::msg(format!(
            "admin info returned HTTP {}",
            response.status()
        )));
    }
    Ok(parse_admin_info(&response.json::<Value>()?))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(0))
        .unwrap_or(0)
}

/// `(nam, thang, ngay, gio, phut, giay)` UTC cua `secs` (thuat toan civil-from-days).
fn civil(secs: i64) -> (i64, i64, i64, i64, i64, i64) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Thoi diem ky SigV4, dang `20261214T093000Z`.
pub fn amz_date(secs: i64) -> String {
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}Z")
}

/// Thoi diem ISO 8601 UTC, dang `2026-12-14T09:30:00Z`.
pub fn iso8601(secs: i64) -> String {
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

fn laravel_error(error: impl std::fmt::Display) -> laravel::Error {
    laravel::Error::msg(error.to_string())
}

fn number(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// Mot so hoac mang so dau tien (MinIO tra `standardscdata` la mang).
fn first_number(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Array(items) => items.first().and_then(Value::as_u64),
        other => other.as_u64(),
    }
}

/// Cong dung luong o dia cua moi may chu. Co ty le erasure thi nhan de ra
/// dung luong dung duoc; dung luong tho cua o hong (`state` khac `ok`) bi bo qua.
pub fn parse_admin_info(info: &Value) -> Option<ProviderSpace> {
    let (mut total, mut used, mut free) = (0u64, 0u64, 0u64);
    for server in info.get("servers")?.as_array()? {
        for drive in server.get("drives").and_then(Value::as_array).into_iter().flatten() {
            if drive.get("state").and_then(Value::as_str).is_some_and(|s| s != "ok") {
                continue;
            }
            total = total.saturating_add(number(drive, "totalspace"));
            used = used.saturating_add(number(drive, "usedspace"));
            free = free.saturating_add(number(drive, "availspace"));
        }
    }
    if total == 0 {
        return None;
    }
    let data = first_number(info.pointer("/backend/standardscdata")).unwrap_or(0);
    let parity = first_number(info.pointer("/backend/standardscparity")).unwrap_or(0);
    if data > 0 && parity > 0 {
        let scale = |bytes: u64| {
            u64::try_from(u128::from(bytes) * u128::from(data) / u128::from(data + parity)).unwrap_or(bytes)
        };
        (total, used, free) = (scale(total), scale(used), scale(free));
    }
    Some(ProviderSpace {
        total: Some(total),
        used: Some(used),
        free: Some(free),
    })
}

fn secret_from(value: &Value) -> Option<String> {
    let secret: Secret = serde_json::from_value(value.clone()).ok()?;
    decrypt_secret(&secret).ok()
}

async fn fetch_webdav(disk: &StorageDisk) -> laravel::Result<Option<ProviderSpace>> {
    match DiskConfig::from_json(&disk.driver, &disk.config).map_err(laravel_error)? {
        DiskConfig::Webdav(config) => webdav_disk::capacity(&config).await,
        _ => Ok(None),
    }
}

async fn fetch_r2(disk: &StorageDisk) -> laravel::Result<Option<ProviderSpace>> {
    let Some(config) = disk.provider_config.as_ref() else {
        return Ok(None);
    };
    let (Some(account), Some(token), Some(bucket)) = (
        config.get("account_id").and_then(Value::as_str),
        config.get("api_token_encrypted").and_then(secret_from),
        match DiskConfig::from_json(&disk.driver, &disk.config) {
            Ok(DiskConfig::S3(s3)) => Some(s3.bucket),
            _ => None,
        },
    ) else {
        return Ok(None);
    };
    let now = unix_now();
    let body = json!({
        "query": R2_STORAGE_QUERY,
        "variables": {
            "accountTag": account,
            "start": iso8601(now - 2 * 24 * 3600),
            "end": iso8601(now),
            "bucketName": bucket,
        },
    });
    let response = client::post("https://api.cloudflare.com/client/v4/graphql")
        .token(token)
        .json(body)
        .timeout(10.seconds())
        .await?;
    if !response.successful() {
        return Err(laravel::Error::msg(format!(
            "R2 analytics returned HTTP {}",
            response.status()
        )));
    }
    Ok(parse_r2_storage(&response.json::<Value>()?))
}

const R2_STORAGE_QUERY: &str = "query R2Storage($accountTag: string!, $start: Time, $end: Time, $bucketName: string) { \
viewer { accounts(filter: { accountTag: $accountTag }) { r2StorageAdaptiveGroups(limit: 1, \
filter: { datetime_geq: $start, datetime_leq: $end, bucketName: $bucketName }, orderBy: [datetime_DESC]) { \
max { payloadSize metadataSize } } } } }";

/// Dung luong da dung cua bucket R2 (payload + metadata); R2 khong co tong dung luong.
pub fn parse_r2_storage(response: &Value) -> Option<ProviderSpace> {
    let max = response.pointer("/data/viewer/accounts/0/r2StorageAdaptiveGroups/0/max")?;
    Some(ProviderSpace {
        total: None,
        used: Some(number(max, "payloadSize").saturating_add(number(max, "metadataSize"))),
        free: None,
    })
}

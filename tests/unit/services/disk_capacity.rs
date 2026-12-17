use app::services::disk_capacity::{ProviderSpace, amz_date, iso8601, parse_admin_info, parse_r2_storage, signature};
use serde_json::json;

#[test]
fn formats_utc_timestamps() {
    // 2013-05-24T00:00:00Z, the date of the AWS SigV4 example below.
    assert_eq!(amz_date(1_369_353_600), "20130524T000000Z");
    assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
    assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
}

/// AWS "GET Object" example from the SigV4 documentation (S3 header-based auth).
#[test]
fn signs_requests_like_the_aws_example() {
    let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let headers = [
        ("host", "examplebucket.s3.amazonaws.com"),
        ("range", "bytes=0-9"),
        ("x-amz-content-sha256", empty),
        ("x-amz-date", "20130524T000000Z"),
    ];
    let sig = signature(
        "GET",
        "/test.txt",
        "",
        &headers,
        empty,
        "us-east-1",
        "s3",
        "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "20130524T000000Z",
    );
    assert_eq!(sig, "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41");
}

#[test]
fn sums_healthy_drives_and_applies_erasure_ratio() {
    let info = json!({
        "backend": { "standardscdata": [2], "standardscparity": 2 },
        "servers": [
            { "drives": [
                { "state": "ok", "totalspace": 1000, "usedspace": 400, "availspace": 600 },
                { "state": "offline", "totalspace": 1000, "usedspace": 0, "availspace": 1000 },
            ]},
            { "drives": [
                { "state": "ok", "totalspace": 1000, "usedspace": 200, "availspace": 800 },
            ]},
        ],
    });
    assert_eq!(
        parse_admin_info(&info),
        Some(ProviderSpace {
            total: Some(1000),
            used: Some(300),
            free: Some(700),
        })
    );
    assert_eq!(parse_admin_info(&json!({ "servers": [] })), None);
}

#[test]
fn reads_r2_used_bytes() {
    let response = json!({ "data": { "viewer": { "accounts": [ { "r2StorageAdaptiveGroups": [
        { "max": { "payloadSize": 1000, "metadataSize": 24 } }
    ] } ] } } });
    assert_eq!(
        parse_r2_storage(&response),
        Some(ProviderSpace {
            total: None,
            used: Some(1024),
            free: None,
        })
    );
    assert_eq!(parse_r2_storage(&json!({ "data": null })), None);
}

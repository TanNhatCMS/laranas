use app::services::dashboard::*;

#[test]
fn status_boundaries() {
    assert_eq!(disk_status(0.0), STATUS_OK);
    assert_eq!(disk_status(69.999), STATUS_OK);
    assert_eq!(disk_status(70.0), STATUS_WARNING);
    assert_eq!(disk_status(90.0), STATUS_WARNING);
    assert_eq!(disk_status(90.001), STATUS_ERROR);
    assert_eq!(disk_status(100.0), STATUS_ERROR);
    assert_eq!(disk_status(f64::NAN), STATUS_ERROR);
}

#[test]
fn percent_from_bytes() {
    assert_eq!(used_percent(0, 0), 0.0);
    assert_eq!(used_percent(100, 30), 70.0);
    assert_eq!(used_percent(100, 200), 0.0);
    assert_eq!(DiskInfo::from_bytes(100, 10).status, STATUS_WARNING);
    assert_eq!(DiskInfo::from_bytes(1000, 99).status, STATUS_ERROR);
}

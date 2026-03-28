use super::*;

#[test]
fn test_parse_gdi_format() {
    let test_content = "3\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2048 track03.bin 0\n";
    let tmp = std::env::temp_dir().join("test_dc.gdi");
    std::fs::write(&tmp, test_content).unwrap();
    let gdi = parse_gdi(tmp.to_str().unwrap()).unwrap();
    assert_eq!(gdi.tracks.len(), 3);
    assert_eq!(gdi.tracks[0].number, 1);
    assert_eq!(gdi.tracks[0].track_type, 4);
    assert_eq!(gdi.tracks[2].sector_size, 2048);
    std::fs::remove_file(tmp).ok();
}

#[test]
fn test_data_track() {
    let gdi = GdiImage {
        tracks: vec![
            GdiTrack { number: 1, lba_start: 0, track_type: 4, sector_size: 2352, filename: "t1.bin".into() },
            GdiTrack { number: 2, lba_start: 450, track_type: 0, sector_size: 2352, filename: "t2.raw".into() },
            GdiTrack { number: 3, lba_start: 45000, track_type: 4, sector_size: 2352, filename: "t3.bin".into() },
        ],
    };
    let dt = gdi.data_track().unwrap();
    assert_eq!(dt.number, 3);
    assert_eq!(dt.lba_start, 45000);
}

#[test]
fn test_ip_track() {
    let gdi = GdiImage {
        tracks: vec![
            GdiTrack { number: 1, lba_start: 0, track_type: 4, sector_size: 2352, filename: "t1.bin".into() },
            GdiTrack { number: 3, lba_start: 45000, track_type: 4, sector_size: 2352, filename: "t3.bin".into() },
        ],
    };
    let ip = gdi.ip_track().unwrap();
    assert_eq!(ip.number, 1);
}

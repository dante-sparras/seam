#![allow(clippy::unwrap_used)]

use std::io::Cursor;

use seam_screen::{ScreenError, take_picture};

#[test]
fn a_picture_has_one_pixel_for_each_pixel_of_its_monitor() {
    let primary = take_picture(None).unwrap();
    assert_eq!(primary.monitor.number, 1);
    assert!(primary.monitor.is_primary);

    for monitor in primary.monitors {
        let picture = take_picture(Some(monitor.number)).unwrap();
        let reader = png::Decoder::new(Cursor::new(&picture.png))
            .read_info()
            .unwrap();
        let info = reader.info();

        assert_eq!(picture.monitor, monitor);
        assert_eq!((info.width, info.height), (monitor.width, monitor.height));
    }
}

#[test]
fn a_monitor_that_is_not_there_is_named() {
    let error = take_picture(Some(99)).unwrap_err();

    assert!(matches!(
        error,
        ScreenError::NoSuchMonitor { wanted: 99, .. }
    ));
}

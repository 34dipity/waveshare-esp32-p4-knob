use device_ui::gallery::SAMPLES;
use sha2::{Digest, Sha256};

use crate::support::{Frame, at, every_pixel};

const RECORDED: [(&str, &str); 36] = [
    (
        "shapes",
        "c29a4e1ea14e2dc2ade6ffdc7f6b7c28b9ea61170aded9838b4d7f666c0e1f2d",
    ),
    (
        "text",
        "493d0a7f26e51fcfc5ad58174025d308348419db50c470e557794a44a573686d",
    ),
    (
        "icons",
        "0039cdea9805ecadba329547b8c6675eebf2a8fab0cdd550890e9dcf310ff695",
    ),
    (
        "layer-with-level",
        "af56ae0a48296c921aff5c9831942c4a8f13b15a71ea1f726d8e5ceedf13caac",
    ),
    (
        "layer-without-level",
        "57def375f52338b374c096aae103e76c1df3bf7af62766c277a40b68f604fec3",
    ),
    (
        "ring-menu",
        "09aeb786cb71e820df3506c5a9b4bfea8f51febac02e891bd5dd1ea1226366fd",
    ),
    (
        "key-grid",
        "75ae210a877d4da10733041ab8b332648dd027713f7d490db39d6b630b618b81",
    ),
    (
        "settings-list",
        "8d53850733189c992c112a31d8eee7561f40633018da9de8318134a8bdb8b8dd",
    ),
    (
        "diagnostics-list",
        "1a229f51f423a8c36b5c88993bba183a9265d8e19bd040504d2fba602c375290",
    ),
    (
        "system-list",
        "b2483be184c27e2f69f6d9907f039ca8ee71d50d5f982c086253b17ff5c2a50d",
    ),
    (
        "device-list",
        "a0fdefb33330c4fbe1b9726bf51a837fa413fcfb9b89e0f3a39d2fd704b51fe2",
    ),
    (
        "wireless-list",
        "cadfbd3e2074782be21bf64fe5264e9603af2ea73ed022a14f541d35a3993e58",
    ),
    (
        "bluetooth-list",
        "b3a4959f0fe650fa164980cd3f60174003d237108909c15091cf65ffa6aaa0db",
    ),
    (
        "bus-sheet",
        "2e8b661c37d11bd7e19712bc7df3f447c3f392e82463a1ef52a9bbd5a91e20ba",
    ),
    (
        "usb-sheet",
        "13fa82436cce9f65601cddd0481d4e6106b484c3b04c585f7930a68805cd3182",
    ),
    (
        "link-sheet",
        "13d244e3ed17b94bf61dbb6261550df5275576eba3e249be23d97a688f92ab92",
    ),
    (
        "profiles-sheet",
        "69d117cc85f1da8c7cf2c803f2ba983d9f2c57cdba4e9f8e7f9c65a320946456",
    ),
    (
        "audio-sheet",
        "06f1dd81ef506c822fe382c9ae472b79a3f83d3da96383b6ebe3f0c7f927455c",
    ),
    (
        "microphones-sheet",
        "db089158432d6d3700a88c430cb0aefb51e61c56797c85b773ecffc8113f369b",
    ),
    (
        "program-sheet",
        "baea7331446fbda1856e03627b34d2e49a1eb9ed394642a7d0bb9648fcdfbc6f",
    ),
    (
        "wifi-sheet",
        "5e6b8a104284c0eb94fd1c4e58d7ab5c3b4e3a5d03a84d6ca70d44d7b9f7d8ea",
    ),
    (
        "card-sheet",
        "b582ace431f00ad1ba5540553a338a3646812ed87a2da1db0aa616c893082788",
    ),
    (
        "display-list",
        "d49326c272e3b1f99afa090eb4a0c1558ae1469d98c6e34da8af7f7ce665bdbd",
    ),
    (
        "battery-charging",
        "979e7234eebd17afe0661209729599ac7a3e965c81423895cbcac1c766447cd9",
    ),
    (
        "tool-list",
        "a21d123e8608e90557372ac24f95a26226544f9e0af35e9a455a029dcf9bef41",
    ),
    (
        "clock",
        "10d0a6c051a4596b46546eec4d3daec5a5dd50dc30af3571dc5c36b720e1f281",
    ),
    (
        "timer-running",
        "0b859c64d77f62f3dda709f534c966109c5c30689ff07616ad18dae5ba832409",
    ),
    (
        "timer-done",
        "1b171661a41c50d76bad31189a40b74d5e2f70ce8714d0bbb1f10e70b9d2ba06",
    ),
    (
        "stopwatch-past-an-hour",
        "b047f4da6539b14ce4cea048a4e1d25113b91a700b8319965842344d4bc818c1",
    ),
    (
        "focus-rest-ready",
        "441ba46ae94cce240729398858086893fc4a174bd08211f82b4fbef28044ff6f",
    ),
    (
        "alarm-on",
        "568edc8e09db9571dc32c591be2dd07cc8c796efa0435627d1e7f9aeeb65db82",
    ),
    (
        "timers-list",
        "acc5308e082df9386f20ce06fabd7bf9d7adf584280588379fbc9b54edf60cad",
    ),
    (
        "host-dial",
        "a4d66bba0226cc89c1bef3408da2f98d55e1e8ede9003cc82098275649f60043",
    ),
    (
        "gauges-sheet",
        "2d6149c0299f9bce32ad309f085bf0ab7cb5e1048b5a4811b8532e5442dd1fd5",
    ),
    (
        "gauges-host-left",
        "dd9a1a1d1fb07bb275207a973ef9ef18656b257326a684815276373f4ca950bf",
    ),
    (
        "gauges-empty",
        "3fd3bfc20bffeab89ad138a4d3ecde9f0115012b896bea7a601ba12ddc15481d",
    ),
];

#[test]
fn every_sample_matches_its_recorded_digest() {
    let names: Vec<&str> = SAMPLES.iter().map(|sample| sample.name).collect();
    let recorded: Vec<&str> = RECORDED.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, recorded);
    for (sample, (_, digest)) in SAMPLES.iter().zip(RECORDED) {
        let mut frame = Frame::new();
        let mut canvas = frame.canvas();
        (sample.draw)(&mut canvas);
        assert_eq!(
            format!("{:x}", Sha256::digest(canvas.pixels())),
            digest,
            "{}",
            sample.name
        );
    }
}

#[test]
fn every_sample_stays_on_the_round_panel_and_draws_something() {
    for sample in SAMPLES {
        let mut frame = Frame::new();
        let mut canvas = frame.canvas();
        (sample.draw)(&mut canvas);
        let mut lit = 0_u32;
        for (x, y, inside) in every_pixel() {
            let pixel = at(&canvas, x, y);
            assert!(pixel == 0 || inside, "{} at {x}, {y}", sample.name);
            lit += u32::from(pixel == 255);
        }
        assert!(lit > 2_000, "{} lights {lit} pixels", sample.name);
    }
}

// Console taper. PulseAudio's software volume is cubic in amplitude.
const MARKS: [(f32, f32); 8] = [
    (0., -80.),
    (0.16, -40.),
    (0.32, -20.),
    (0.48, -10.),
    (0.62, -5.),
    (0.76, 0.),
    (0.85, 6.),
    (1., 12.),
];
pub const UNITY: f32 = 0.76;
pub fn level(position: f32, master: bool) -> f32 {
    let t = position.clamp(0., 1.) * if master { UNITY } else { 1. };
    if t <= 0. {
        return 0.;
    }
    let pair = MARKS.windows(2).find(|p| t <= p[1].0).unwrap();
    let [(a, l), (b, h)] = [pair[0], pair[1]];
    let db = l + (h - l) * (t - a) / (b - a);
    10f32.powf(db / 60.)
}
pub fn position(volume: f32, master: bool) -> f32 {
    if volume <= 0. {
        return 0.;
    }
    let db = (60. * volume.log10()).clamp(-80., if master { 0. } else { 12. });
    let pair = MARKS.windows(2).find(|p| db <= p[1].1).unwrap();
    let [(a, l), (b, h)] = [pair[0], pair[1]];
    (a + (b - a) * (db - l) / (h - l)) / if master { UNITY } else { 1. }
}
pub fn label(v: f32) -> String {
    if v <= 0. {
        return "−∞ dB".into();
    }
    let db = 60. * v.log10();
    if db.abs() < 0.05 {
        "0.0 dB".into()
    } else {
        format!("{db:+.1} dB")
    }
}
#[test]
fn taper_round_trip() {
    for master in [true, false] {
        for i in 0..=1000 {
            let t = i as f32 / 1000.;
            assert!((position(level(t, master), master) - t).abs() < 0.0001);
        }
    }
    assert_eq!(level(UNITY, false), 1.);
    assert_eq!(level(1., true), 1.);
    assert_eq!(label(level(1., false)), "+12.0 dB");
}

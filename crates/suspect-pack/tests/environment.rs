use suspect_pack::{Card, set_card};
use suspect_shader::emit::rr_enabled;

#[test]
fn a_pack_is_the_same_whatever_the_environment_says_of_ray_reconstruction() {
    // SAFETY: this program has one test, and nothing else has begun.
    unsafe { std::env::set_var("SUSPECT_NATIVE_RR", "1") };
    assert!(rr_enabled(), "the converter asks the environment");
    let card = Card { nvidia: true, amd: false, rdna2: false, rdna3: false, going_on: false, clean: false, one_view: false, intel: false, lanes: 32, rays: true, tries: 0, touches: 0 };
    set_card(card);
    assert!(!rr_enabled(), "a pack's programs come out as they do for Ray Reconstruction in Classic");
}

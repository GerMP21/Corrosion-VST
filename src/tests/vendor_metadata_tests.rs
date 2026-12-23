
use super::Corrosion;
use nih_plug::prelude::Plugin;

/// Hosts show the vendor's site and contact; both used to be empty.
#[test]
fn vendor_url_and_email_are_set() {
    assert_eq!(Corrosion::URL, "https://corrosion-vst.org/");
    assert_eq!(Corrosion::EMAIL, "g.martinez@synaptech-solutions.com");
}

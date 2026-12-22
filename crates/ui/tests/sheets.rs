//! The game's own sheets hold together.

use im_ui::Ui;

#[test]
fn every_style_font_picture_and_tooltip_the_sheets_name_exists() {
    let ui = Ui::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/ui").as_ref()).unwrap();
    assert_eq!(ui.problems(), Vec::<String>::new());
}

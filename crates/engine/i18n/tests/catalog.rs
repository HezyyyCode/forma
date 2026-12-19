//! Integration checks for generated APIs and fallback.
use forma_i18n::*;
catalog! {mod ui {
    default "en-US"=>"tests/en.ftl",
    "ar-EG"=>"tests/ar.ftl",
    "zh-Hans"=>"tests/en.ftl",
    "zh-Hant"=>"tests/en.ftl",
    "de-DE"=>"tests/en.ftl",
}}
#[test]
fn locales_and_formats() -> Result<(), Box<dyn std::error::Error>> {
    let en = ui::CATALOG.default_locale();
    let ar = ui::CATALOG.resolve("ar_eg");
    assert_eq!(ui::CATALOG.resolve("zh_TW").tag(), "zh-Hant");
    assert_eq!(ui::CATALOG.resolve("zh_cn").tag(), "zh-Hans");
    assert_eq!(ui::CATALOG.resolve("???"), en);
    assert!(ar.direction().is_rtl());
    assert_eq!(en.text(ui::title()), "Forma • Score");
    assert_eq!(ar.text(ui::title_hint()), "Open");
    assert_eq!(ui::CATALOG.missing().count(), 3);
    assert_eq!(en.plain(ui::items(0)), "Empty");
    assert_eq!(ar.plain(ui::items(2)), "عنصران");
    assert_eq!(ar.plain(ui::items(5)), "٥ عناصر");
    assert_eq!(
        ar.plain(ui::player("A\u{202e}lice\u{e017}", 1234)),
        "١٬٢٣٤ نقاط • \u{2068}Alice�\u{2069}"
    );
    assert_eq!(ui::CATALOG.resolve("de").number(-1250.75), "-1.250,75");
    assert_eq!(en.plain(ui::rate(0.25)), "25%");
    assert_eq!(
        en.plain(ui::day(
            Date::new(2024, 2, 29).ok_or("date")?,
            Time::new(13, 5).ok_or("time")?
        )),
        "02/29/2024 at 01:05 PM"
    );
    assert!(Date::new(2023, 2, 29).is_none());
    assert!(ui::CATALOG.lookup("items", &[]).is_err());
    assert_eq!(
        en.plain(ui::CATALOG.lookup("items", &[("n", Value::Number(3.into()))])?),
        "3 items"
    );
    Ok(())
}

catalog! {mod regional {
    default "en-US"=>"tests/en.ftl",
    "ar"=>"tests/ar.ftl",
    "ar-EG"=>"tests/region.ftl",
}}

#[test]
fn fallback_uses_the_message_catalog_and_parent_language() {
    let viewer = ui::CATALOG.resolve("ar_EG");
    assert_eq!(viewer.text(regional::title()), "النتيجة");
    assert_eq!(viewer.plain(regional::items(2)), "عنصران");
    assert_eq!(viewer.text(regional::title_hint()), "Open");
    assert_eq!(viewer.text(ui::title()), "النقاط");
    for locale in ui::CATALOG.locales() {
        assert!(
            locale
                .number(-1234.56)
                .chars()
                .all(|ch| locale.number_charset().contains(ch))
        );
    }
}

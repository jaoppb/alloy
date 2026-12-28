//! The portal client against a scripted bus on a socket of its own.

use std::io::{Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use super::*;
use crate::domain::ui_font::{UiFontRole, UiFontSize, UiFontSlant, UiFontWeight};

/// A reply message, written the way a bus writes one.
fn reply(serial: u32, body_signature: &str, body: &[u8], error: Option<&str>) -> Vec<u8> {
    let mut fields = vec![5, 1, b'u', 0];
    fields.extend(serial.to_le_bytes());
    if let Some(name) = error {
        fields.resize(fields.len().next_multiple_of(8), 0);
        fields.extend([4, 1, b's', 0]);
        fields.extend(u32::try_from(name.len()).unwrap().to_le_bytes());
        fields.extend(name.bytes());
        fields.push(0);
    }
    fields.resize(fields.len().next_multiple_of(8), 0);
    fields.extend([8, 1, b'g', 0, u8::try_from(body_signature.len()).unwrap()]);
    fields.extend(body_signature.bytes());
    fields.push(0);
    let mut message = vec![b'l', if error.is_some() { 3 } else { 2 }, 0, 1];
    message.extend(u32::try_from(body.len()).unwrap().to_le_bytes());
    message.extend(1_u32.to_le_bytes());
    message.extend(u32::try_from(fields.len()).unwrap().to_le_bytes());
    message.extend(fields);
    message.resize(message.len().next_multiple_of(8), 0);
    message.extend(body);
    message
}

fn text_reply(serial: u32, text: &str) -> Vec<u8> {
    let mut body = vec![1, b's', 0, 0];
    body.extend(u32::try_from(text.len()).unwrap().to_le_bytes());
    body.extend(text.bytes());
    body.push(0);
    reply(serial, "v", &body, None)
}

fn number_reply(serial: u32, number: f64) -> Vec<u8> {
    let mut body = vec![1, b'd', 0, 0, 0, 0, 0, 0];
    body.extend(number.to_le_bytes());
    reply(serial, "v", &body, None)
}

fn missing(serial: u32) -> Vec<u8> {
    reply(
        serial,
        "s",
        &[0; 5],
        Some("org.freedesktop.portal.Error.NotFound"),
    )
}

/// A bus that accepts the authentication, then writes `answers` and stays
/// open. Returns its address.
fn scripted_bus(answers: Vec<u8>) -> BusAddress {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let name = format!("alloy-portal-test-{}-{number}", std::process::id()).into_bytes();
    let listener =
        UnixListener::bind_addr(&SocketAddr::from_abstract_name(&name).unwrap()).unwrap();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve(stream, &answers);
    });
    BusAddress::Abstract(name)
}

fn serve(mut stream: UnixStream, answers: &[u8]) {
    let mut heard = [0; 256];
    let read = stream.read(&mut heard).unwrap();
    assert!(heard[..read].starts_with(b"\0AUTH EXTERNAL "));
    stream.write_all(b"OK 0123456789abcdef\r\n").unwrap();
    let _ = stream.write_all(answers);
    // Read until the client hangs up.
    while stream.read(&mut heard).is_ok_and(|read| read > 0) {}
}

fn soon() -> Instant {
    Instant::now().checked_add(Duration::from_secs(5)).unwrap()
}

fn caption(fonts: &UiFonts) -> (&str, f64, u16) {
    let font = fonts.get(UiFontRole::Caption).unwrap();
    let size = font.size().pixels();
    (font.family().as_str(), size, font.weight().value())
}

#[test]
fn the_gnome_font_is_scaled_and_given_to_every_role() {
    let answers = [
        text_reply(2, "Adwaita Sans 12"),
        number_reply(3, 1.5),
        missing(4),
    ]
    .concat();

    let fonts = ask(&scripted_bus(answers), soon()).unwrap();

    assert_eq!(caption(&fonts), ("Adwaita Sans", 24.0, 400));
    assert!(
        UiFontRole::ALL
            .iter()
            .all(|role| fonts.get(*role).is_some())
    );
}

#[test]
fn the_kde_font_answers_where_there_is_no_gnome_one() {
    let answers = [
        missing(2),
        missing(3),
        text_reply(4, "Noto Sans,9,-1,5,700,0,0,0,0,0"),
    ]
    .concat();

    let fonts = ask(&scripted_bus(answers), soon()).unwrap();

    assert_eq!(caption(&fonts), ("Noto Sans", 12.0, 700));
}

#[test]
fn an_old_portal_is_asked_again_with_read() {
    let unknown = |serial| reply(serial, "s", &[0; 5], Some(UNKNOWN_METHOD));
    // `Read` wraps the value in a second variant.
    let mut nested = vec![1, b'v', 0, 1, b's', 0, 0, 0];
    nested.extend(7_u32.to_le_bytes());
    nested.extend(b"Sans 12\0");
    let answers = [
        unknown(2),
        unknown(3),
        unknown(4),
        reply(5, "v", &nested, None),
        missing(6),
        missing(7),
    ]
    .concat();

    let fonts = ask(&scripted_bus(answers), soon()).unwrap();

    assert_eq!(caption(&fonts), ("Sans", 16.0, 400));
}

#[test]
fn a_silent_bus_is_given_up_at_the_deadline() {
    let address = scripted_bus(Vec::new());
    let started = Instant::now();

    let fonts = ask(
        &address,
        started.checked_add(Duration::from_millis(100)).unwrap(),
    );

    assert_eq!(fonts, None);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_message_claiming_more_than_the_limit_is_refused() {
    let mut huge = text_reply(2, "Sans 11");
    huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());

    assert_eq!(ask(&scripted_bus(huge), soon()), None);
}

#[test]
fn no_damaged_reply_panics() {
    let good = text_reply(2, "Adwaita Sans 11");
    for length in 0..good.len() {
        let _ = wire::decode_reply(&good[..length]);
    }
    for index in 0..good.len() {
        for value in [0, 1, 0x7f, 0xff] {
            let mut damaged = good.clone();
            damaged[index] = value;
            let _ = wire::decode_reply(&damaged);
        }
    }
}

#[test]
fn only_bounded_unix_socket_addresses_are_used() {
    let parse = |value: &str| BusAddress::parse(value.as_bytes());

    assert_eq!(
        parse("tcp:host=localhost,port=1;unix:path=/run/a%20b,guid=0"),
        Some(BusAddress::Path("/run/a b".into()))
    );
    assert_eq!(
        parse("unix:abstract=/tmp/dbus-1,guid=0"),
        Some(BusAddress::Abstract(b"/tmp/dbus-1".to_vec()))
    );
    for refused in [
        "",
        "tcp:host=localhost",
        "unix:path=relative/bus",
        "unix:path=/run/%00",
        "unix:path=/run/%z0",
        "unix:path=/run/%2",
        &format!("unix:path=/{}", "a".repeat(200)),
    ] {
        assert_eq!(parse(refused), None, "{refused}");
    }
}

#[test]
fn pango_descriptions_keep_the_family_and_read_the_style() {
    let font = font_string::from_pango("Inter Variable Semi-Bold Italic 9").unwrap();

    assert_eq!(font.family().as_str(), "Inter Variable");
    assert_eq!(font.size(), UiFontSize::from_pixels(12.0).unwrap());
    assert_eq!(font.weight(), UiFontWeight::new(600).unwrap());
    assert_eq!(font.slant(), UiFontSlant::Italic);
    assert_eq!(
        font_string::from_pango("Cantarell, 15px").map(|font| font.size().pixels()),
        Some(15.0)
    );
    for refused in ["", "11", "Sans", "Sans 0", "Sans 9999", "Sans NaN"] {
        assert_eq!(font_string::from_pango(refused), None, "{refused}");
    }
}

#[test]
fn qt_strings_of_both_generations_are_read() {
    let old = font_string::from_qt("Noto Sans,-1,13,5,75,1,0,0,0,0").unwrap();

    assert_eq!(old.size(), UiFontSize::from_pixels(13.0).unwrap());
    assert_eq!(old.weight().value(), 700);
    assert_eq!(old.slant(), UiFontSlant::Italic);
    assert_eq!(font_string::from_qt("Noto Sans"), None);
}

/// Accepts any plausible answer: a machine without a portal answers nothing.
#[test]
fn the_real_session_answers_something_plausible_or_nothing() {
    let fonts = ui_fonts(soon());

    for role in UiFontRole::ALL {
        assert!(
            fonts
                .get(role)
                .is_none_or(|font| font.size().pixels() >= 1.0)
        );
    }
}

/// Prints what this machine answers; `cargo test -- --ignored --nocapture`.
#[test]
#[ignore = "shows the answer of the desktop it runs on"]
fn show_the_real_answer() {
    let started = Instant::now();
    let fonts = ui_fonts(soon());
    println!(
        "{:?} after {:?}",
        fonts.get(UiFontRole::Caption),
        started.elapsed()
    );
}

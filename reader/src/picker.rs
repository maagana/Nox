// Asks the desktop to let the reader choose something. Every desktop has its own window
// for that, so Nox does not bring one: it sends one question over D-Bus and waits.

use std::collections::HashMap;
use std::error::Error;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use rustbus::connection::Timeout;
use rustbus::connection::ll_conn::force_finish_on_error;
use rustbus::message_builder::MarshalledMessage;
use rustbus::standard_messages::add_match;
use rustbus::wire::{ObjectPath, marshal, unmarshal};
use rustbus::{MessageBuilder, MessageType, RpcConn};

type Fallible<T> = Result<T, Box<dyn Error>>;

/// Waits until something is chosen, so this belongs on its own thread. None when the
/// reader changed their mind.
/// The portal has one window for everything, so `_folder` changes nothing here.
pub fn ask(_folder: bool) -> Fallible<Option<PathBuf>> {
    let mut bus = RpcConn::session_conn(Timeout::Infinite)?;
    send(
        &mut bus,
        add_match("type='signal',interface='org.freedesktop.portal.Request',member='Response'"),
    )?;
    let mut question = MessageBuilder::new()
        .call("OpenFile")
        .at("org.freedesktop.portal.Desktop")
        .on("/org/freedesktop/portal/desktop")
        .with_interface("org.freedesktop.portal.FileChooser")
        .build();
    let options: HashMap<&str, marshal::traits::Variant<&str>> = HashMap::new();
    question.body.push_param3("", "Open", options)?;

    // The reply only names the request. The choice comes later, as a signal from it.
    let reply = send(&mut bus, question)?;
    let request: ObjectPath<&str> = reply.body.parser().get()?;
    loop {
        let signal = bus.wait_signal(Timeout::Infinite)?;
        let from = signal.dynheader.object.as_deref();
        if from == Some(request.as_ref()) && signal.dynheader.member.as_deref() == Some("Response")
        {
            return choice(&signal);
        }
    }
}

fn send(bus: &mut RpcConn, message: MarshalledMessage) -> Fallible<MarshalledMessage> {
    let mut message = message;
    let serial = bus
        .send_message(&mut message)?
        .write_all()
        .map_err(force_finish_on_error)?;
    let reply = bus.wait_response(serial, Timeout::Infinite)?;
    if reply.typ == MessageType::Error {
        return Err(reply.dynheader.error_name.unwrap_or_default().into());
    }
    Ok(reply)
}

fn choice(signal: &MarshalledMessage) -> Fallible<Option<PathBuf>> {
    let mut body = signal.body.parser();
    let ended: u32 = body.get()?;
    if ended != 0 {
        return Ok(None);
    }
    let answer: HashMap<&str, unmarshal::traits::Variant> = body.get()?;
    let uris: Vec<&str> = answer.get("uris").ok_or("no uris")?.get()?;
    Ok(uris.first().and_then(|uri| local(uri)))
}

/// `file:///a%20book` is `/a book`. File names are bytes, not always readable text.
fn local(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path = rest[rest.find('/')?..].as_bytes();
    let hex = |at: usize| (*path.get(at)? as char).to_digit(16);
    let mut bytes = Vec::with_capacity(path.len());
    let mut at = 0;
    while at < path.len() {
        match (path[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                bytes.push(byte);
                at += 1;
            }
        }
    }
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uri_becomes_the_path_it_names() {
        for (uri, path) in [
            ("file:///home/a/Giordano%20Bruno.nox", "/home/a/Giordano Bruno.nox"),
            ("file://localhost/b%C3%BCcher", "/bücher"),
            ("file:///100%25%2", "/100%%2"),
            ("file:///", "/"),
        ] {
            assert_eq!(local(uri), Some(PathBuf::from(path)));
        }
        assert_eq!(local("https://example.com/a.nox"), None);
        assert_eq!(local("file://"), None);
    }
}

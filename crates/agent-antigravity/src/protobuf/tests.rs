use super::*;
use crate::test_support::ProtoWriter;

#[test]
fn fields_are_read_by_number_and_wire_type() {
    let bytes = ProtoWriter::default()
        .varint(1, 150)
        .fixed64(2, 7)
        .fixed32(3, 9)
        .string(4, "abc")
        .packed(5, &[1, 300])
        .varint(5, 2)
        .finish();
    let message = Message::parse(&bytes).unwrap();
    assert_eq!(message.varint(1), Some(150));
    assert_eq!(message.varint(2), None);
    assert_eq!(message.varint(3), None);
    assert_eq!(message.string(4).unwrap(), Some("abc"));
    assert_eq!(message.varints(5).unwrap(), vec![1, 300, 2]);
    assert_eq!(message.varint(9), None);
}

#[test]
fn broken_bytes_are_errors_not_panics() {
    let rows: [(&str, Vec<u8>, ProtoError); 5] = [
        (
            "length past the end",
            vec![0x0a, 0x05, 0x61],
            ProtoError::Truncated,
        ),
        ("group wire type", vec![0x0b], ProtoError::BadWireType(3)),
        (
            "field number zero",
            vec![0x00, 0x01],
            ProtoError::BadFieldNumber,
        ),
        (
            "varint longer than ten bytes",
            vec![
                0x08, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01,
            ],
            ProtoError::VarintTooLong,
        ),
        ("fixed64 cut short", vec![0x09, 0x01], ProtoError::Truncated),
    ];
    for (name, bytes, expected) in rows {
        assert_eq!(Message::parse(&bytes).unwrap_err(), expected, "{name}");
    }
}

#[test]
fn a_string_that_is_not_utf8_is_an_error() {
    let bytes = ProtoWriter::default().bytes(1, &[0xff]).finish();
    let message = Message::parse(&bytes).unwrap();
    assert_eq!(message.string(1), Err(ProtoError::BadUtf8));
}

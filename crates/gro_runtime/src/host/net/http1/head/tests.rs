use super::*;

/// Reads `bytes` as one head, whole.
fn read(bytes: &[u8]) -> Result<Option<ResponseHead>, HeadFault> {
    HeadReader::default().read(&mut &*bytes)
}

/// A head of `size` bytes, most of them one value.
fn head_of(size: usize) -> Vec<u8> {
    let mut bytes = b"HTTP/1.1 200 OK\r\nA: ".to_vec();
    bytes.resize(size - 4, b'v');
    bytes.extend(b"\r\n\r\n");
    bytes
}

#[test]
fn a_head_is_as_long_as_its_limit_and_no_longer() {
    assert!(read(&head_of(HEAD_LIMIT)).unwrap().is_some());
    assert_eq!(read(&head_of(HEAD_LIMIT + 1)), Err(HeadFault::TooLong));
}

#[test]
fn a_line_past_the_limit_is_refused_before_it_ends() {
    let mut reader = HeadReader::default();
    let line = vec![b'v'; HEAD_LIMIT + 1];
    assert_eq!(reader.read(&mut &line[..HEAD_LIMIT]), Ok(None));
    assert_eq!(
        reader.read(&mut &line[HEAD_LIMIT..]),
        Err(HeadFault::TooLong)
    );
}

#[test]
fn a_head_has_as_many_fields_as_its_limit_and_no_more() {
    let head = |count| format!("HTTP/1.1 200 OK\n{}\n", "a:\n".repeat(count));
    let read_of = |count| read(head(count).as_bytes());
    let fields = read_of(FIELD_COUNT_LIMIT).unwrap().unwrap().fields;
    assert_eq!(fields.len(), FIELD_COUNT_LIMIT);
    assert_eq!(
        read_of(FIELD_COUNT_LIMIT + 1),
        Err(HeadFault::TooManyFields)
    );
}

/// What was taken is never given again, so a head that comes a byte at a time
/// is scanned once and not once a byte.
#[test]
fn a_head_takes_each_byte_once() {
    let bytes = head_of(HEAD_LIMIT);
    let mut reader = HeadReader::default();
    let (last, before) = bytes.split_last().unwrap();
    for byte in before {
        let mut input = std::slice::from_ref(byte);
        assert_eq!(reader.read(&mut input), Ok(None));
        assert!(input.is_empty());
    }
    let head = reader.read(&mut std::slice::from_ref(last)).unwrap();
    assert_eq!(head, read(&bytes).unwrap());
    assert!(head.is_some());
}

#[test]
fn a_reader_reads_the_head_after_a_head_with_a_limit_of_its_own() {
    let mut bytes = head_of(HEAD_LIMIT);
    bytes.extend(head_of(HEAD_LIMIT));
    bytes.extend(b"body");
    let mut input = &*bytes;
    let mut reader = HeadReader::default();
    assert_eq!(reader.read(&mut input).unwrap().unwrap().fields.len(), 1);
    assert_eq!(reader.read(&mut input).unwrap().unwrap().fields.len(), 1);
    assert_eq!(input, b"body");
}

#[test]
fn a_line_is_judged_as_it_ends() {
    assert_eq!(read(b"SSH-2.0-x\r\n"), Err(HeadFault::StatusLine));
    assert_eq!(read(b"HTTP/1.1 200 OK\r\nA\r\n"), Err(HeadFault::NoColon));
}

#[test]
fn a_debug_holds_no_value_and_no_reason() {
    let head = read(b"HTTP/1.1 200 secret\r\nLocation: /secret\r\n\r\n");
    let debug = format!("{:?}", head.unwrap().unwrap());
    assert_eq!(
        debug,
        r#"ResponseHead { status: 200, fields: [Field("Location")], .. }"#
    );
    let mut reader = HeadReader::default();
    reader
        .read(&mut b"HTTP/1.1 200 OK\r\nA: secret".as_slice())
        .unwrap();
    assert_eq!(format!("{reader:?}"), "HeadReader { .. }");
}

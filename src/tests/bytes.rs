use super::load;

fn bytes(text: &str) -> String {
    load(&format!(
        "(require (ashly bytes))
(record pixel (r :uint8) (g :uint8) (b :uint16))
(record header (magic (vector :uint8 2)) (size :uint32) (p pixel) (scale :float32) (big :uint64))
{text}"
    ))
}

fn kind(call: &str) -> String {
    bytes(&format!("(try {call} (fn (e kind) kind))"))
}

#[test]
fn read_gives_each_number_type_in_either_order() {
    let data = "(vector :uint8 1 2 3 4 5 6 7 248)";
    for (kind, little, big) in [
        (":uint8", "1", "1"),
        (":int8", "1", "1"),
        (":uint16", "513", "258"),
        (":int16", "513", "258"),
        (":uint32", "67_305_985", "16_909_060"),
        (":uint64", "17_872_260_264_855_011_841", "72_623_859_790_383_096"),
        (":int64", "-574_483_808_854_539_775", "72_623_859_790_383_096"),
    ] {
        let read = |order: &str| bytes(&format!("(bytes:read {data} {kind} 0 :order {order})"));
        assert_eq!(read(":little"), little, "{kind}");
        assert_eq!(read(":big"), big, "{kind}");
    }
    assert_eq!(bytes(&format!("(bytes:read {data} :int8 7)")), "-8");
    assert_eq!(bytes(&format!("(bytes:read {data} :uint16 6 :order :big)")), "2_040");
    assert_eq!(bytes("(bytes:read (vector :uint8 0 0 192 63) :float32 0)"), "1.5f");
    assert_eq!(bytes("(bytes:read (vector :uint8 63 248 0 0 0 0 0 0) :float64 0 :order :big)"), "1.5");
    assert_eq!(bytes("(bytes:read (vector :uint8 0 0 0 0 0 0 0 128) :float64 0)"), "0.0");
}

#[test]
fn write_puts_a_number_at_a_position_and_read_gets_it_back() {
    assert_eq!(bytes("(bytes:write (fill :uint8 6) :uint32 1 305_419_896)"), "[0 120 86 52 18 0]");
    assert_eq!(bytes("(bytes:write (fill :uint8 6) :uint32 1 305_419_896 :order :big)"), "[0 18 52 86 120 0]");
    assert_eq!(bytes("(bytes:write (fill :uint8 2) :int16 0 -2)"), "[254 255]");
    assert_eq!(
        bytes(
            "(every? (fn ((kind value)) (every? (fn (order) (= (bytes:read (bytes:write (fill :uint8 9) kind 1 value :order order) kind 1 :order order) value)) '(:little :big)))
                     (list (list :int8 -128) (list :uint16 65_535) (list :int32 -7) (list :uint64 18_446_744_073_709_551_615) (list :int64 -1) (list :float32 -2.5f) (list :float64 12_345.625)))"
        ),
        "true"
    );
}

#[test]
fn write_writes_in_place_only_what_nothing_else_holds() {
    assert_eq!(bytes("(let ((a (fill :uint8 2)) (b (bytes:write a :uint8 0 9))) (list a b))"), "([0 0] [9 0])");
    assert_eq!(
        bytes(
            "(let ((buf (fill :uint8 40_000))) (for (i 10_000) (set buf (bytes:write buf :uint32 (* i 4) i))) (bytes:read buf :uint32 39_996))"
        ),
        "9_999"
    );
}

#[test]
fn records_read_and_write_as_c_lays_them_out() {
    let header = "(header :magic (vector :uint8 77 90) :size 1000 :p (pixel :r 1 :g 2 :b 515) :scale 0.5f :big 1)";
    assert_eq!(
        bytes(&format!("(bytes:write (fill :uint8 24) 'header 0 {header} :order :big)")),
        "[77 90 0 0 0 0 3 232 1 2 2 3 63 0 0 0 0 0 0 0 0 0 0 1]"
    );
    assert_eq!(
        bytes(&format!("(bytes:write (fill :uint8 24) 'header 0 {header})")),
        "[77 90 0 0 232 3 0 0 1 2 3 2 0 0 0 63 1 0 0 0 0 0 0 0]"
    );
    for order in [":little", ":big"] {
        assert_eq!(
            bytes(&format!(
                "(let ((h {header})) (= (bytes:read (bytes:write (fill :uint8 30) 'header 3 h :order {order}) 'header 3 :order {order}) h))"
            )),
            "true"
        );
    }
    assert_eq!(bytes("(bytes:read (vector :uint8 9 8 1 0) 'pixel 0)"), "#[pixel :r 9 :g 8 :b 1]");
    assert_eq!(
        bytes("(bytes:write (fill :uint8 4) 'pixel 0 (header))"),
        "4:1: not of type pixel: #[header :magic [0 0] :size 0 :p #[pixel :r 0 :g 0 :b 0] :scale 0.0f :big 0]"
    );
}

#[test]
fn floats_that_are_not_finite_are_refused() {
    assert_eq!(bytes("(bytes:read (fill :uint8 8 :with 255) :float64 0)"), "4:1: float out of range: NaN");
    assert_eq!(bytes("(bytes:read (vector :uint8 0 0 128 127) :float32 0)"), "4:1: float out of range: inf");
    assert_eq!(bytes("(bytes:read (vector :uint8 0 0 128 255) :float32 0)"), "4:1: float out of range: -inf");
    assert_eq!(bytes("(bytes:read (fill :uint8 24 :with 255) 'header 0)"), "4:1: float out of range: NaN");
    assert_eq!(kind("(bytes:read (fill :uint8 8 :with 255) :float64 0)"), ":arithmetic");
}

#[test]
fn positions_types_orders_and_values_are_checked() {
    assert_eq!(bytes("(bytes:read (fill :uint8 4) :uint32 1)"), "4:1: no such element: 4");
    assert_eq!(bytes("(bytes:read (fill :uint8 4) :uint8 9)"), "4:1: no such element: 9");
    assert_eq!(bytes("(bytes:write (fill :uint8 4) :uint16 -1 0)"), "4:1: no such element: -1");
    assert_eq!(kind("(bytes:read (fill :uint8 4) :uint32 1)"), ":missing");
    assert_eq!(kind("(bytes:read (fill :uint8 4) :uint8 1.0)"), ":type");
    assert_eq!(bytes("(bytes:read (fill :uint8 4) :any 0)"), "4:1: not a type of numbers: :any");
    assert_eq!(bytes("(bytes:read (fill :uint8 4) :string 0)"), "4:1: not a vector's type: :string");
    assert_eq!(bytes("(bytes:read (fill :uint8 4) :uint8 0 :order :middle)"), "4:1: not a byte order: :middle");
    assert_eq!(kind("(bytes:read (fill :uint8 4) :uint8 0 :order :middle)"), ":value");
    assert_eq!(bytes("(bytes:read (fill :uint16 4) :uint8 0)"), "4:1: not of type (vector :uint8): [0 0 0 0]");
    assert_eq!(kind("(bytes:read \"abcd\" :uint8 0)"), ":type");
    assert_eq!(bytes("(bytes:write (fill :uint8 4) :uint8 0 256)"), "4:1: out of range for uint8: 256");
    assert_eq!(kind("(bytes:write (fill :uint8 4) :int32 0 1.5)"), ":type");
    assert_eq!(kind("(bytes:write (fill :uint8 4) :float32 0 1.5)"), ":type");
}

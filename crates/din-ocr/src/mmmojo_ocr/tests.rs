use super::launch::resolve_native_launch;
use super::messages::{
    decode_v3_response, decode_v4_handshake, decode_v4_response, encode_v4_request, V3Message,
};
use super::protobuf::{push_bytes_field, push_tag, push_varint};
use super::recognize_image_native;
use din_core::PhysicalRect;
use std::path::Path;
#[test]
fn encodes_v4_request_and_decodes_v4_response() {
    let req = encode_v4_request(7, r"C:\tmp\sample.png");
    assert!(!req.is_empty());

    // 构造一个模拟的 OCRResultLine（text="Din", left=10, top=20, right=110, bottom=50）
    let mut line = Vec::new();
    push_bytes_field(&mut line, 2, b"Din");
    for (field, val) in [(5u32, 10.0f32), (6, 20.0), (7, 110.0), (8, 50.0)] {
        push_tag(&mut line, field, 5);
        line.extend_from_slice(&val.to_le_bytes());
    }

    let mut info = Vec::new();
    push_bytes_field(&mut info, 3, &line);
    push_tag(&mut info, 4, 0);
    push_varint(&mut info, 800);
    push_tag(&mut info, 5, 0);
    push_varint(&mut info, 600);

    let mut resp = Vec::new();
    push_tag(&mut resp, 1, 0);
    push_varint(&mut resp, 7);
    push_tag(&mut resp, 2, 0);
    push_varint(&mut resp, 0);
    push_bytes_field(&mut resp, 3, &info);

    let (task_id, decoded) = decode_v4_response(&resp, (800, 600)).expect("应成功解析 v4 响应");
    assert_eq!(task_id, 7);
    let ocr = decoded.expect("err_code=0 应返回识别结果");
    assert_eq!(ocr.lines.len(), 1);
    assert_eq!(ocr.lines[0].text, "Din");
    assert_eq!(ocr.lines[0].bounds, PhysicalRect::new(10, 20, 100, 30));
}

#[test]
fn decodes_v3_proto3_omitted_zero_type_and_normalized_boxes() {
    // Proto3 省略 type=0 且 OcrResult 宽高为 0 时，应正确解析并利用图像尺寸还原归一化坐标。
    let mut line = Vec::new();
    push_bytes_field(&mut line, 2, "微信3.9识别".as_bytes());
    for (field, val) in [(5u32, 0.1f32), (6, 0.2), (7, 0.6), (8, 0.4)] {
        push_tag(&mut line, field, 5);
        line.extend_from_slice(&val.to_le_bytes());
    }

    let mut ocr_res = Vec::new();
    push_bytes_field(&mut ocr_res, 1, &line);

    let mut resp = Vec::new();
    // 故意省略 field 1 (type = 0)
    push_tag(&mut resp, 2, 0);
    push_varint(&mut resp, 42);
    push_bytes_field(&mut resp, 4, &ocr_res);

    match decode_v3_response(&resp, (1000, 500)).expect("应成功解析 v3 响应") {
        V3Message::Result(id, Ok(ocr)) => {
            assert_eq!(id, 42);
            assert_eq!(ocr.lines.len(), 1);
            assert_eq!(ocr.lines[0].text, "微信3.9识别");
            assert_eq!(ocr.lines[0].bounds, PhysicalRect::new(100, 100, 500, 100));
        }
        _ => panic!("期望解析为 V3Message::Result"),
    }

    // 同时验证 Init 握手消息 (type=1, err_code=0)
    let mut init_msg = Vec::new();
    push_tag(&mut init_msg, 1, 0);
    push_varint(&mut init_msg, 1);
    assert!(matches!(
        decode_v3_response(&init_msg, (0, 0)),
        Some(V3Message::Init(0))
    ));
}

#[test]
fn decodes_v4_handshake_flag() {
    let mut msg = Vec::new();
    push_tag(&mut msg, 1, 0);
    push_varint(&mut msg, 1);
    assert!(decode_v4_handshake(&msg));
}

#[test]
#[ignore]
fn live_local_wxocr_smoke_test() {
    let detected = crate::detect_local_ocr_paths();
    let ocr = detected.ocr_exe_path.expect("未检测到本地 OCR 组件");
    let dir = detected.runtime_dir.expect("未检测到运行库目录");
    let spec = resolve_native_launch(&ocr, &dir).expect("未满足内置直连条件");
    let sample = std::env::var("DIN_OCR_SAMPLE").expect("请设置 DIN_OCR_SAMPLE");
    let res = recognize_image_native(&spec, Path::new(&sample), 1000, 1000)
        .expect("内置直连 OCR 识别失败");
    assert!(!res.lines.is_empty(), "识别结果不应为空");
    for line in &res.lines {
        println!(
            "LINE [{:?}] ({} words): {}",
            line.bounds,
            line.words.len(),
            line.text
        );
    }
}

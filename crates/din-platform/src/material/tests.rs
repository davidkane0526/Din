use super::abi::{
    edge_to_abi, DkmCapabilitiesV1, DkmControlShapeV1, DkmGlassEdgeV1, DkmGlassParamsV1,
    DkmMaterialResult, DKM_ABI_VERSION_1,
};
use super::session::LiveSessions;
use super::{material_abi_version, GlassParams};
use din_core::GlassEdge;
use std::mem::size_of;
use std::sync::Mutex;
#[test]
fn abi_struct_layouts_match_c_header() {
    assert_eq!(size_of::<DkmGlassParamsV1>(), 52);
    assert_eq!(size_of::<DkmControlShapeV1>(), 24);
    assert_eq!(size_of::<DkmMaterialResult>(), 20);
    assert_eq!(size_of::<DkmCapabilitiesV1>(), 28);
    assert_eq!(size_of::<DkmGlassEdgeV1>(), 24);

    let edge = edge_to_abi(&GlassEdge::default());
    let edge_base = std::ptr::addr_of!(edge) as usize;
    assert_eq!(std::ptr::addr_of!(edge.intensity) as usize - edge_base, 20);
    assert_eq!(edge.struct_size, 24);

    let sample = GlassParams::default().to_abi();
    let base = std::ptr::addr_of!(sample) as usize;
    let policy_off = std::ptr::addr_of!(sample.blend_policy) as usize - base;
    assert_eq!(policy_off, 48);
}

#[test]
fn detached_sessions_are_not_detached_again() {
    let live = LiveSessions(Mutex::new(Vec::new()));
    live.add(1, 10);
    live.add(1, 11);
    live.add(2, 20);
    live.add(1, 10); // 同一窗口重复挂载只算一个会话
    assert_eq!(live.take_thread(1), vec![11, 10]);
    assert!(!live.remove(10));
    assert!(live.remove(20)); // 其他线程的会话不受影响
    assert!(!live.remove(20));
}

#[test]
fn glass_edge_abi_clamps() {
    let edge = edge_to_abi(&GlassEdge {
        thickness_dip: 40.0,
        light_angle_deg: -45.0,
        intensity: 900.0,
    });
    assert_eq!(edge.thickness_dip, 16.0);
    assert_eq!(edge.layers, 2);
    assert_eq!(edge.light_angle_deg, 315.0);
    assert_eq!(edge.intensity, 200.0);
}

#[test]
fn abi_version_matches_expected() {
    assert_eq!(material_abi_version(), DKM_ABI_VERSION_1);
}

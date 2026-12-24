//! 本平台还没有实现的识别方式：始终报告不可用，让调用方回退或提示。

use din_core::{tr, CapturedFrame, OcrEngine, OcrError, OcrProviderKind, OcrResult};

pub(crate) struct MissingEngine(pub OcrProviderKind);

impl OcrEngine for MissingEngine {
    fn kind(&self) -> OcrProviderKind {
        self.0
    }

    fn name(&self) -> &'static str {
        match self.0 {
            OcrProviderKind::LocalOcr => tr!("本地 OCR", "Local OCR"),
            _ => tr!("系统离线 OCR", "System offline OCR"),
        }
    }

    fn is_available(&self) -> bool {
        false
    }

    fn recognize(&self, _: &CapturedFrame) -> Result<OcrResult, OcrError> {
        Err(OcrError::Unavailable(self.name().into()))
    }
}

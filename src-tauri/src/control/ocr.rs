//! Windows WinRT OCR (`Windows.Media.Ocr`) text recognition and bounding-box lookup.

use crate::control::vision::BgraFrame;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct OcrLine {
    pub text: String,
    pub rect: [i32; 4], // screen coords [x, y, w, h]
}

#[derive(Debug, Clone, Serialize)]
pub struct OcrOutput {
    pub lang: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<OcrLine>>,
}

#[cfg(windows)]
mod win {
    use super::{BgraFrame, OcrLine, OcrOutput};
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    pub fn available_langs() -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(list) = OcrEngine::AvailableRecognizerLanguages() {
            let count = list.Size().unwrap_or(0);
            for i in 0..count {
                if let Ok(lang) = list.GetAt(i) {
                    if let Ok(tag) = lang.LanguageTag() {
                        out.push(tag.to_string());
                    }
                }
            }
        }
        out
    }

    fn create_engine(lang_tag: Option<&str>) -> Result<(OcrEngine, String), String> {
        if let Some(tag) = lang_tag.map(str::trim).filter(|s| !s.is_empty()) {
            let hs = HSTRING::from(tag);
            let lang = Language::CreateLanguage(&hs)
                .map_err(|e| format!("Invalid OCR language '{}': {}", tag, e))?;
            let eng = OcrEngine::TryCreateFromLanguage(&lang)
                .map_err(|e| format!("OCR language '{}' not installed: {}", tag, e))?;
            return Ok((eng, tag.to_string()));
        }
        if let Ok(eng) = OcrEngine::TryCreateFromUserProfileLanguages() {
            let tag = eng
                .RecognizerLanguage()
                .and_then(|l| l.LanguageTag())
                .map(|t| t.to_string())
                .unwrap_or_else(|_| "profile".to_string());
            return Ok((eng, tag));
        }
        let langs = available_langs();
        if let Some(first) = langs.first() {
            return create_engine(Some(first));
        }
        Err("No Windows OCR language packs available".to_string())
    }

    pub fn recognize_frame(
        frame: &BgraFrame,
        lang: Option<&str>,
        with_lines: bool,
    ) -> Result<OcrOutput, String> {
        let (engine, used_lang) = create_engine(lang)?;

        let writer = DataWriter::new().map_err(|e| format!("DataWriter failed: {}", e))?;
        writer
            .WriteBytes(&frame.bgra)
            .map_err(|e| format!("WriteBytes failed: {}", e))?;
        let buffer = writer
            .DetachBuffer()
            .map_err(|e| format!("DetachBuffer failed: {}", e))?;

        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            frame.width as i32,
            frame.height as i32,
        )
        .map_err(|e| format!("CreateCopyFromBuffer failed: {}", e))?;

        let res = engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| format!("RecognizeAsync failed: {}", e))?
            .get()
            .map_err(|e| format!("RecognizeAsync wait failed: {}", e))?;

        let full_text = res.Text().map(|s| s.to_string()).unwrap_or_default();

        let lines = if with_lines {
            let mut collected = Vec::new();
            if let Ok(ocr_lines) = res.Lines() {
                let count = ocr_lines.Size().unwrap_or(0);
                for i in 0..count {
                    if let Ok(line) = ocr_lines.GetAt(i) {
                        let text = line.Text().map(|s| s.to_string()).unwrap_or_default();
                        let mut min_x = f32::MAX;
                        let mut min_y = f32::MAX;
                        let mut max_x = 0f32;
                        let mut max_y = 0f32;
                        if let Ok(words) = line.Words() {
                            let wc = words.Size().unwrap_or(0);
                            for j in 0..wc {
                                if let Ok(w) = words.GetAt(j) {
                                    if let Ok(r) = w.BoundingRect() {
                                        min_x = min_x.min(r.X);
                                        min_y = min_y.min(r.Y);
                                        max_x = max_x.max(r.X + r.Width);
                                        max_y = max_y.max(r.Y + r.Height);
                                    }
                                }
                            }
                        }
                        let rect = if min_x < f32::MAX {
                            [
                                frame.x + min_x.round() as i32,
                                frame.y + min_y.round() as i32,
                                (max_x - min_x).round().max(1.0) as i32,
                                (max_y - min_y).round().max(1.0) as i32,
                            ]
                        } else {
                            [frame.x, frame.y, 0, 0]
                        };
                        collected.push(OcrLine { text, rect });
                    }
                }
            }
            Some(collected)
        } else {
            None
        };

        Ok(OcrOutput {
            lang: used_lang,
            text: full_text,
            lines,
        })
    }

    /// Finds the tightest word or line bounding box matching `query` (case-insensitive) in screen coords.
    pub fn find_text_rect(
        frame: &BgraFrame,
        query: &str,
        lang: Option<&str>,
    ) -> Result<Option<OcrLine>, String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Err("Empty OCR query".to_string());
        }
        let (engine, _) = create_engine(lang)?;

        let writer = DataWriter::new().map_err(|e| format!("DataWriter failed: {}", e))?;
        writer
            .WriteBytes(&frame.bgra)
            .map_err(|e| format!("WriteBytes failed: {}", e))?;
        let buffer = writer
            .DetachBuffer()
            .map_err(|e| format!("DetachBuffer failed: {}", e))?;

        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            frame.width as i32,
            frame.height as i32,
        )
        .map_err(|e| format!("CreateCopyFromBuffer failed: {}", e))?;

        let res = engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| format!("RecognizeAsync failed: {}", e))?
            .get()
            .map_err(|e| format!("RecognizeAsync wait failed: {}", e))?;

        let Ok(ocr_lines) = res.Lines() else {
            return Ok(None);
        };
        let count = ocr_lines.Size().unwrap_or(0);
        let mut line_fallback: Option<OcrLine> = None;

        for i in 0..count {
            let Ok(line) = ocr_lines.GetAt(i) else {
                continue;
            };
            let line_text = line.Text().map(|s| s.to_string()).unwrap_or_default();
            let line_lower = line_text.to_lowercase();

            if let Ok(words) = line.Words() {
                let wc = words.Size().unwrap_or(0);
                for j in 0..wc {
                    if let Ok(w) = words.GetAt(j) {
                        let wt = w.Text().map(|s| s.to_string()).unwrap_or_default();
                        let wtl = wt.to_lowercase();
                        if wtl == needle || (!needle.contains(' ') && wtl.contains(&needle)) {
                            if let Ok(r) = w.BoundingRect() {
                                return Ok(Some(OcrLine {
                                    text: wt,
                                    rect: [
                                        frame.x + r.X.round() as i32,
                                        frame.y + r.Y.round() as i32,
                                        r.Width.round().max(1.0) as i32,
                                        r.Height.round().max(1.0) as i32,
                                    ],
                                }));
                            }
                        }
                    }
                }

                if line_fallback.is_none() && line_lower.contains(&needle) {
                    let mut min_x = f32::MAX;
                    let mut min_y = f32::MAX;
                    let mut max_x = 0f32;
                    let mut max_y = 0f32;
                    for j in 0..wc {
                        if let Ok(w) = words.GetAt(j) {
                            if let Ok(r) = w.BoundingRect() {
                                min_x = min_x.min(r.X);
                                min_y = min_y.min(r.Y);
                                max_x = max_x.max(r.X + r.Width);
                                max_y = max_y.max(r.Y + r.Height);
                            }
                        }
                    }
                    if min_x < f32::MAX {
                        line_fallback = Some(OcrLine {
                            text: line_text,
                            rect: [
                                frame.x + min_x.round() as i32,
                                frame.y + min_y.round() as i32,
                                (max_x - min_x).round().max(1.0) as i32,
                                (max_y - min_y).round().max(1.0) as i32,
                            ],
                        });
                    }
                }
            }
        }

        Ok(line_fallback)
    }
}

#[cfg(windows)]
pub use win::{find_text_rect, recognize_frame};

#[cfg(not(windows))]
pub fn recognize_frame(
    _frame: &BgraFrame,
    _lang: Option<&str>,
    _with_lines: bool,
) -> Result<OcrOutput, String> {
    Err("WinRT OCR is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn find_text_rect(
    _frame: &BgraFrame,
    _query: &str,
    _lang: Option<&str>,
) -> Result<Option<OcrLine>, String> {
    Err("WinRT OCR is currently supported only on Windows".to_string())
}

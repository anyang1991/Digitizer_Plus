// Digitizer Plus — Tauri 命令层
// 坐标变换与点匹配算法按公开数学方法独立实现，设计理念受 Engauge Digitizer 启发。

mod calibration;
pub use calibration::{
    AxisScale, GraphPoint, PolarCalibration, ScreenPoint, TernaryCalibration, XyCalibration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::ImageFormat;
use serde::Serialize;
use std::io::Cursor;
use std::path::Path;
use tauri::{DragDropEvent, Emitter, EventTarget, WindowEvent};

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! Digitizer Plus core is alive.", name)
}

/// 应用启动时的版本信息（供前端日志显示）
#[tauri::command]
fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// 打开图片文件对话框，返回 base64 编码的图片与文件名
#[tauri::command]
fn import_image() -> Result<ImagePayload, String> {
    let path = rfd::FileDialog::new()
        .add_filter(
            "图片文件",
            &["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff"],
        )
        .set_title("导入图表图片")
        .pick_file()
        .ok_or("未选择文件")?;
    read_image(&path)
}

fn read_image(path: &Path) -> Result<ImagePayload, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取文件失败: {}", e))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    image_payload(name, bytes)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImagePayload {
    name: String,
    mime: &'static str,
    width: u32,
    height: u32,
    data_base64: String,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ImageDropEvent {
    Enter,
    Leave,
    Loaded { image: ImagePayload },
    Failed { message: String },
}

fn image_payload(name: String, mut bytes: Vec<u8>) -> Result<ImagePayload, String> {
    let mut format = image::guess_format(&bytes).map_err(|e| format!("无法解析图片: {}", e))?;
    let img = image::load_from_memory_with_format(&bytes, format)
        .map_err(|e| format!("无法解析图片: {}", e))?;
    // Windows WebView 无法直接显示 TIFF，保留原尺寸并转为 PNG 供画布显示。
    if format == ImageFormat::Tiff {
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png)
            .map_err(|e| format!("无法转换 TIFF 图片: {}", e))?;
        bytes = png.into_inner();
        format = ImageFormat::Png;
    }

    Ok(ImagePayload {
        name,
        mime: format.to_mime_type(),
        width: img.width(),
        height: img.height(),
        data_base64: STANDARD.encode(&bytes),
    })
}

/// 将 CSV 文本保存到用户选择的文件
#[tauri::command]
fn export_csv_file(csv: String) -> Result<String, String> {
    let path = rfd::FileDialog::new()
        .add_filter("CSV 文件", &["csv"])
        .set_file_name("digitized_data.csv")
        .set_title("导出数据")
        .save_file()
        .ok_or("未选择保存位置")?;
    std::fs::write(&path, csv).map_err(|e| format!("写入失败: {}", e))?;
    Ok(path.to_string_lossy().to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .on_window_event(|window, event| {
            let WindowEvent::DragDrop(event) = event else {
                return;
            };
            let payload = match event {
                DragDropEvent::Enter { paths, .. } if !paths.is_empty() => ImageDropEvent::Enter,
                DragDropEvent::Leave => ImageDropEvent::Leave,
                DragDropEvent::Drop { paths, .. } => {
                    match paths.first().map(|path| read_image(path)) {
                        Some(Ok(image)) => ImageDropEvent::Loaded { image },
                        Some(Err(message)) => ImageDropEvent::Failed { message },
                        None => ImageDropEvent::Leave,
                    }
                }
                _ => return,
            };
            let _ = window.emit_to(EventTarget::labeled(window.label()), "image-drop", payload);
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            app_version,
            import_image,
            export_csv_file
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_payload_matches_the_canvas_contract() {
        let original = image::RgbaImage::from_pixel(2, 3, image::Rgba([255, 0, 0, 128]));
        for format in [ImageFormat::Png, ImageFormat::Tiff] {
            let mut input = Cursor::new(Vec::new());
            original.write_to(&mut input, format).unwrap();
            let name = format!("chart.{}", format.extensions_str()[0]);
            let payload = image_payload(name.clone(), input.into_inner()).unwrap();
            let json = serde_json::to_value(payload).unwrap();

            assert_eq!(json["name"], name);
            assert_eq!(json["mime"], "image/png");
            assert_eq!(json["width"], 2);
            assert_eq!(json["height"], 3);
            let bytes = STANDARD
                .decode(json["dataBase64"].as_str().unwrap())
                .unwrap();
            let rendered = image::load_from_memory_with_format(&bytes, ImageFormat::Png).unwrap();
            assert_eq!(rendered.into_rgba8(), original);
        }
    }
}

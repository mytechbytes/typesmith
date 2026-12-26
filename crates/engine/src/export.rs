//! Writing a document out: PDF and its archival forms, and page images.

use std::io::{Cursor, Read, Write};
use std::num::NonZeroUsize;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use typst::foundations::{Datetime, Smart};
use typst::layout::PageRanges;
use typst_pdf::{PdfOptions, PdfStandard, PdfStandards, Timestamp};

use crate::layout::Renderer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportFormat {
    Pdf,
    /// PDF/A-2b, for long-term keeping.
    PdfA2b,
    /// PDF/A-3b, which also allows attached files.
    PdfA3b,
    Png,
    Jpeg,
    Svg,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf | Self::PdfA2b | Self::PdfA3b => "pdf",
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Svg => "svg",
        }
    }

    /// Whether each page is a file of its own.
    pub fn per_page(self) -> bool {
        matches!(self, Self::Png | Self::Jpeg | Self::Svg)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportOptions {
    pub format: ExportFormat,
    /// Pages such as `1-3, 5`. Empty means all of them.
    #[serde(default)]
    pub pages: String,
    /// Dots per inch of PNG and JPEG pictures.
    #[serde(default = "default_dpi")]
    pub dpi: u32,
}

fn default_dpi() -> u32 {
    150
}

/// One written file. `page` is absent when it holds the whole selection.
pub struct Exported {
    pub page: Option<usize>,
    pub bytes: Vec<u8>,
}

/// The page numbers asked for, in order and without repeats.
pub fn page_numbers(spec: &str, count: usize) -> Result<Vec<usize>, String> {
    if spec.trim().is_empty() {
        return Ok((1..=count).collect());
    }
    let number = |text: &str| match text.trim().parse::<usize>() {
        Ok(n) if (1..=count).contains(&n) => Ok(n),
        Ok(n) => Err(format!("There is no page {n}; the document has {count}.")),
        Err(_) => Err(format!("\"{}\" is not a page number.", text.trim())),
    };
    let mut pages = std::collections::BTreeSet::new();
    for part in spec.split(',').filter(|p| !p.trim().is_empty()) {
        let (from, to) = match part.split_once('-') {
            Some((from, to)) => (number(from)?, number(to)?),
            None => (number(part)?, number(part)?),
        };
        if from > to {
            return Err(format!("\"{}\" runs backwards.", part.trim()));
        }
        pages.extend(from..=to);
    }
    if pages.is_empty() {
        return Err("No pages were chosen.".into());
    }
    Ok(pages.into_iter().collect())
}

/// Puts named files into one ZIP.
/// The most files an archive may hold.
const MAX_FILES: usize = 2000;

/// Writes the files of `packed` into `folder`, and nowhere else.
pub fn unpack(packed: &[u8], folder: &Path, max_bytes: usize) -> Result<(), String> {
    let mut archive = ::zip::ZipArchive::new(Cursor::new(packed))
        .map_err(|_| "The template is not a ZIP file.")?;
    if archive.len() > MAX_FILES {
        return Err("The template has too many files.".into());
    }
    let mut left = max_bytes as u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();
        let inside = entry
            .enclosed_name()
            .filter(|_| !entry.is_symlink() && !name.contains('\\') && !name.starts_with('/'))
            .ok_or(format!("{name} is not a file inside the template."))?;
        let target = folder.join(inside);
        let parent = target.parent().unwrap_or(folder);
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot write {name}: {e}"))?;
        // Read with a limit: what an archive says about sizes is not trusted.
        let mut bytes = Vec::new();
        entry
            .by_ref()
            .take(left + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Cannot read {name}: {e}"))?;
        left = left
            .checked_sub(bytes.len() as u64)
            .ok_or("The template is over the size limit.")?;
        std::fs::write(&target, bytes).map_err(|e| format!("Cannot write {name}: {e}"))?;
    }
    Ok(())
}

pub fn zip(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut archive = ::zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = ::zip::write::SimpleFileOptions::default();
    for (name, bytes) in files {
        archive
            .start_file(name.as_str(), options)
            .map_err(|e| e.to_string())?;
        archive.write_all(bytes).map_err(|e| e.to_string())?;
    }
    let written = archive.finish().map_err(|e| e.to_string())?;
    Ok(written.into_inner())
}

/// The time now in UTC, which PDF/A requires a file to carry.
fn now() -> Option<Datetime> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days since 1970 to a calendar date, counting years from March.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * from_march + 2) / 5 + 1;
    let month = if from_march < 10 {
        from_march + 3
    } else {
        from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    Datetime::from_ymd_hms(
        year as i32,
        month as u8,
        day as u8,
        (rest / 3600) as u8,
        (rest / 60 % 60) as u8,
        (rest % 60) as u8,
    )
}

impl Renderer {
    /// Writes the document as asked. An error is a message for the person.
    pub fn export(&mut self, text: &str, asked: &ExportOptions) -> Result<Vec<Exported>, String> {
        let (document, problems) = self.compile(text);
        let Some(document) = document else {
            let first = problems.iter().find(|d| d.error);
            return Err(first.map_or("unknown error".into(), |d| d.message.clone()));
        };
        let count = document.pages().len();
        let pages = page_numbers(&asked.pages, count)?;

        if !asked.format.per_page() {
            let standards = match asked.format {
                ExportFormat::PdfA2b => vec![PdfStandard::A_2b],
                ExportFormat::PdfA3b => vec![PdfStandard::A_3b],
                _ => Vec::new(),
            };
            let some = (pages.len() < count).then(|| {
                PageRanges::new(
                    pages
                        .iter()
                        .map(|&n| NonZeroUsize::new(n)..=NonZeroUsize::new(n))
                        .collect(),
                )
            });
            let options = PdfOptions {
                standards: PdfStandards::new(&standards).map_err(|e| e.message().to_string())?,
                // Structure tags describe every page, so a selection goes without.
                tagged: some.is_none(),
                page_ranges: some,
                timestamp: now().map(Timestamp::new_utc),
                creator: Smart::Auto,
                ..Default::default()
            };
            let bytes = typst_pdf::pdf(&document, &options).map_err(|errors| {
                errors
                    .first()
                    .map_or("unknown error".into(), |e| e.message.to_string())
            })?;
            return Ok(vec![Exported { page: None, bytes }]);
        }

        let dpi = asked.dpi.clamp(36, 600);
        pages
            .into_iter()
            .map(|number| {
                let page = &document.pages()[number - 1];
                let bytes = match asked.format {
                    ExportFormat::Svg => typst_svg::svg(page, &Default::default()).into_bytes(),
                    format => {
                        let options = typst_render::RenderOptions {
                            pixel_per_pt: (f64::from(dpi) / 72.0).into(),
                            render_bleed: false,
                        };
                        let picture = typst_render::render(page, &options);
                        if format == ExportFormat::Png {
                            picture.encode_png().map_err(|e| e.to_string())?
                        } else {
                            jpeg(picture.width(), picture.height(), picture.data())?
                        }
                    }
                };
                Ok(Exported {
                    page: Some(number),
                    bytes,
                })
            })
            .collect()
    }
}

/// JPEG has no transparency, so what is see-through is laid on white.
fn jpeg(width: u32, height: u32, premultiplied: &[u8]) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity(premultiplied.len() / 4 * 3);
    for pixel in premultiplied.as_chunks::<4>().0 {
        let white = 255 - pixel[3];
        rgb.extend(pixel[..3].iter().map(|c| c.saturating_add(white)));
    }
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

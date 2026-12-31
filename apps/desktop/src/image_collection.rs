//! Explicit file collections; bounded decoded pixels and no application state.

use anyhow::{Context, Result, bail, ensure};
use image::RgbaImage;
use serde_json::json;
use std::{ffi::OsString, io::Write as _, path::Path};

fn text(value: &OsString) -> Result<&str> {
    value.to_str().context("Option must be valid UTF-8")
}

fn fresh_output(path: &Path, png_only: bool) -> Result<()> {
    let format = app_core::ImageExportFormat::from_path(path)?;
    ensure!(
        !png_only || format == app_core::ImageExportFormat::Png,
        "Difference output must use .png"
    );
    ensure!(
        std::fs::symlink_metadata(path)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound),
        "Output already exists or is unavailable"
    );
    Ok(())
}

fn print_result(value: serde_json::Value, completed: &str) -> Result<()> {
    let mut output = std::io::stdout().lock();
    (|| {
        writeln!(output, "{value}")?;
        output.flush()
    })()
    .with_context(|| format!("{completed}; could not write the JSON result"))
}

fn save(pixels: RgbaImage, destination: &Path) -> Result<app_core::ImageExportFormat> {
    Ok(crate::cli::frame(pixels).save_image_as(
        destination,
        app_core::DEFAULT_JPEG_QUALITY,
        app_core::ExportSize::Original,
    )?)
}

pub fn run(args: &[OsString]) -> Result<()> {
    match args.first().map(OsString::as_os_str) {
        Some(command) if command == "combine" => combine(args),
        Some(command) if command == "compare" => compare(args),
        Some(command) if command == "split" => split(args),
        _ => bail!("Unknown image collection command; use --help"),
    }
}

fn combine(args: &[OsString]) -> Result<()> {
    ensure!(
        (5..=19).contains(&args.len()),
        "Usage: shotlet image combine horizontal|vertical OUTPUT INPUT INPUT [INPUT...] (2–16 inputs)"
    );
    let horizontal = match text(&args[1])? {
        "horizontal" => true,
        "vertical" => false,
        _ => bail!("Combine direction must be horizontal or vertical"),
    };
    let destination = Path::new(&args[2]);
    fresh_output(destination, false)?;
    let count = args.len() - 3;
    let output = app_core::combine_image_files(&args[3..], horizontal)?;
    let (width, height) = output.dimensions();
    let format = save(output, destination)?;
    print_result(
        json!({"format":format.extension(),"width":width,"height":height,"inputs":count}),
        "Combined image was saved",
    )
}

fn compare(args: &[OsString]) -> Result<()> {
    ensure!(
        args.len() == 4,
        "Usage: shotlet image compare FIRST SECOND OUTPUT.png"
    );
    let destination = Path::new(&args[3]);
    fresh_output(destination, true)?;
    let mut first = app_core::load_editor_image(Path::new(&args[1]))?;
    let remaining = app_core::MAX_CAPTURE_BYTES - u64::try_from(first.as_raw().len())?;
    let second = app_core::load_editor_image_with_limit(Path::new(&args[2]), remaining)?;
    ensure!(
        first.dimensions() == second.dimensions(),
        "Compared images must have identical dimensions"
    );
    let (width, height) = first.dimensions();
    let mut changed = 0_u64;
    for (left, right) in first.pixels_mut().zip(second.pixels()) {
        if *left != *right {
            changed += 1;
        }
        let alpha = left[3].abs_diff(right[3]);
        for channel in 0..3 {
            left[channel] = left[channel].abs_diff(right[channel]).max(alpha);
        }
        left[3] = 255;
    }
    drop(second);
    save(first, destination)?;
    print_result(
        json!({"format":"png","width":width,"height":height,"changed_pixels":changed,"total_pixels":u64::from(width)*u64::from(height)}),
        "Difference image was saved",
    )
}

fn split(args: &[OsString]) -> Result<()> {
    ensure!(
        args.len() == 7,
        "Usage: shotlet image split INPUT DIRECTORY --columns N --rows N"
    );
    let (mut columns, mut rows) = (None, None);
    for pair in args[3..].as_chunks::<2>().0 {
        let field = match text(&pair[0])? {
            "--columns" => &mut columns,
            "--rows" => &mut rows,
            _ => bail!("Unknown image split option; use --help"),
        };
        ensure!(field.is_none(), "Duplicate image split option");
        let value: u32 = text(&pair[1])?
            .parse()
            .context("Grid values must be whole numbers")?;
        ensure!((1..=16).contains(&value), "Grid values must be 1–16");
        *field = Some(value);
    }
    let columns = columns.context("Missing --columns")?;
    let rows = rows.context("Missing --rows")?;
    ensure!(columns * rows <= 64, "Split supports at most 64 tiles");
    let directory = Path::new(&args[2]);
    ensure!(
        directory.metadata()?.is_dir(),
        "Split destination must be an existing empty directory"
    );
    ensure!(
        std::fs::read_dir(directory)?.next().transpose()?.is_none(),
        "Split destination must be empty"
    );
    let source = app_core::load_editor_image(Path::new(&args[1]))?;
    let (width, height) = source.dimensions();
    ensure!(
        width.is_multiple_of(columns) && height.is_multiple_of(rows),
        "Image dimensions must divide evenly by the grid"
    );
    let (tile_width, tile_height) = (width / columns, height / rows);
    let files: Vec<_> = (1..=columns * rows)
        .map(|index| format!("tile-{index:03}.png"))
        .collect();
    for name in &files {
        fresh_output(&directory.join(name), true)?;
    }
    for (index, name) in files.iter().enumerate() {
        let x = index as u32 % columns * tile_width;
        let y = index as u32 / columns * tile_height;
        let tile = image::imageops::crop_imm(&source, x, y, tile_width, tile_height).to_image();
        save(tile, &directory.join(name)).with_context(|| format!("Split stopped after {index} completed tile(s); completed tile-NNN.png files remain in {}", directory.display()))?;
    }
    let count = files.len();
    print_result(
        json!({"completed":count,"columns":columns,"rows":rows,"tile_width":tile_width,"tile_height":tile_height,"files":files}),
        &format!(
            "All {count} split tiles were saved in {}",
            directory.display()
        ),
    )
}

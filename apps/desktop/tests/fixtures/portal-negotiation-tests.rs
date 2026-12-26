// Included by the owned private portal fixture; these are metadata-only SDK checks.
/// Run the installed SPA's own filter; `None` means it refused the pair.
fn native_filter(source: &[u8], offer: &[u8], reverse: bool) -> Result<Option<Vec<u8>>> {
    use pipewire::spa::sys;
    const CAPACITY: usize = 64 * 1024;
    // SPA pods are 8-byte aligned.
    let load = |bytes: &[u8]| -> Result<Vec<u64>> {
        let header = size_of::<sys::spa_pod>();
        ensure!(
            (header..=CAPACITY).contains(&bytes.len())
                && u32::from_ne_bytes(bytes[..4].try_into()?) as usize <= bytes.len() - header,
            "Invalid private pod"
        );
        let mut words = vec![0u64; bytes.len().div_ceil(8)];
        for (word, chunk) in words.iter_mut().zip(bytes.chunks(8)) {
            let mut value = [0; 8];
            value[..chunk.len()].copy_from_slice(chunk);
            *word = u64::from_ne_bytes(value);
        }
        Ok(words)
    };
    let (source, offer) = (load(source)?, load(offer)?);
    let (first, second) = if reverse { (&offer, &source) } else { (&source, &offer) };
    let mut output = vec![0u64; CAPACITY / 8];
    // SAFETY: both inputs are aligned pods whose declared size lies inside their buffers;
    // the builder writes only into `output`, which outlives every returned pointer.
    unsafe {
        let mut builder: sys::spa_pod_builder = std::mem::zeroed();
        builder.data = output.as_mut_ptr().cast();
        builder.size = CAPACITY as u32;
        let mut result: *mut sys::spa_pod = std::ptr::null_mut();
        if sys::spa_pod_filter(
            &mut builder,
            &mut result,
            first.as_ptr().cast(),
            second.as_ptr().cast(),
        ) < 0
        {
            return Ok(None);
        }
        ensure!(!result.is_null(), "Native filter returned no pod");
        let size = (*result).size as usize + size_of::<sys::spa_pod>();
        ensure!(size <= CAPACITY, "Native filter exceeded its buffer");
        sys::spa_pod_object_fixate(result.cast());
        Ok(Some(std::slice::from_raw_parts(result.cast::<u8>(), size).to_vec()))
    }
}
fn source_format_pod(
    video: pipewire::spa::param::video::VideoFormat,
    color: Option<[u32; 4]>,
) -> Result<Vec<u8>> {
    source_format_pod_fields(video, color, None)
}
fn source_format_pod_fields(
    video: pipewire::spa::param::video::VideoFormat,
    color: Option<[u32; 4]>,
    omit: Option<u32>,
) -> Result<Vec<u8>> {
    use pipewire::spa;
    let mut object = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaType,
            Id,
            spa::param::format::MediaType::Video
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaSubtype,
            Id,
            spa::param::format::MediaSubtype::Raw
        ),
        spa::pod::property!(spa::param::format::FormatProperties::VideoFormat, Id, video),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoSize,
            Rectangle,
            spa::utils::Rectangle {
                width: 4,
                height: 3
            }
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFramerate,
            Fraction,
            spa::utils::Fraction { num: 30, denom: 1 }
        )
    );
    if let Some(values) = color {
        for (key, value) in [
            spa::sys::SPA_FORMAT_VIDEO_colorRange,
            spa::sys::SPA_FORMAT_VIDEO_colorMatrix,
            spa::sys::SPA_FORMAT_VIDEO_colorPrimaries,
            spa::sys::SPA_FORMAT_VIDEO_transferFunction,
        ]
        .into_iter()
        .zip(values)
        {
            if omit != Some(key) {
                object.properties.push(spa::pod::Property::new(
                    key,
                    spa::pod::Value::Id(spa::utils::Id(value)),
                ));
            }
        }
    }
    Ok(spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )?
    .0
    .into_inner())
}
fn dual_source_format_pod() -> Result<Vec<u8>> {
    use pipewire::spa;
    let object = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaType,
            Id,
            spa::param::format::MediaType::Video
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaSubtype,
            Id,
            spa::param::format::MediaSubtype::Raw
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            spa::param::video::VideoFormat::RGBA_F16,
            spa::param::video::VideoFormat::RGBA_F16,
            spa::param::video::VideoFormat::RGBA
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoSize,
            Rectangle,
            spa::utils::Rectangle {
                width: 4,
                height: 3
            }
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFramerate,
            Fraction,
            spa::utils::Fraction { num: 30, denom: 1 }
        )
    );
    Ok(spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )?
    .0
    .into_inner())
}
#[test]
#[ignore = "explicit native installed-SPA header oracle; generated metadata only"]
fn managed_format_offers_use_real_spa_mandatory_filtering() -> Result<()> {
    use pipewire::spa;
    let offers = negotiated_formats::offers(None)?;
    let full = [
        spa::sys::SPA_VIDEO_COLOR_RANGE_0_255,
        spa::sys::SPA_VIDEO_COLOR_MATRIX_RGB,
        spa::sys::SPA_VIDEO_COLOR_PRIMARIES_BT2020,
        spa::sys::SPA_VIDEO_TRANSFER_GAMMA10,
    ];
    for reverse in [false, true] {
        for (name, video, color, expected) in [
            (
                "untagged-float",
                spa::param::video::VideoFormat::RGBA_F16,
                None,
                vec![false, false, false],
            ),
            (
                "untagged-rgb8",
                spa::param::video::VideoFormat::RGBA,
                None,
                vec![false, false, true],
            ),
            (
                "tagged-float",
                spa::param::video::VideoFormat::RGBA_F16,
                Some(full),
                vec![cfg!(target_endian = "little"), false, false],
            ),
            (
                "tagged-rgb8",
                spa::param::video::VideoFormat::RGBA,
                Some(full),
                vec![false, true, false],
            ),
        ] {
            let source = source_format_pod(video, color)?;
            for (index, offer) in offers.iter().enumerate() {
                let result = native_filter(&source, offer, reverse)?;
                ensure!(
                    result.is_some() == expected[index],
                    "Native SPA filter mismatch: {name}, offer {index}, reverse={reverse}"
                );
                if let Some(result) = result {
                    let mut info = spa::param::video::VideoInfoRaw::new();
                    info.parse(
                        spa::pod::Pod::from_bytes(&result)
                            .context("Native filter returned invalid pod")?,
                    )?;
                    ensure!(
                        info.format() == video
                            && info.size()
                                == spa::utils::Rectangle {
                                    width: 4,
                                    height: 3
                                },
                        "Native filtering changed the source raster/format"
                    );
                    ensure!(
                        [
                            info.color_range(),
                            info.color_matrix(),
                            info.color_primaries(),
                            info.transfer_function()
                        ] == color.unwrap_or([0; 4]),
                        "Native filtering invented or changed color tags"
                    );
                }
            }
        }
    }
    let source = dual_source_format_pod()?;
    for reverse in [false, true] {
        for (index, offer) in offers.iter().enumerate() {
            let result = native_filter(&source, offer, reverse)?;
            ensure!(
                result.is_some() == (index == 2),
                "Dual source did not filter exclusively to legacy RGB8"
            );
            if let Some(result) = result {
                let mut info = spa::param::video::VideoInfoRaw::new();
                info.parse(
                    spa::pod::Pod::from_bytes(&result)
                        .context("Invalid filtered dual pod")?,
                )?;
                ensure!(
                    info.format() == spa::param::video::VideoFormat::RGBA
                        && [
                            info.color_range(),
                            info.color_matrix(),
                            info.color_primaries(),
                            info.transfer_function()
                        ] == [0; 4],
                    "Dual-source filter selected float or invented color tags"
                );
            }
        }
    }
    for omit in [
        spa::sys::SPA_FORMAT_VIDEO_colorRange,
        spa::sys::SPA_FORMAT_VIDEO_colorMatrix,
        spa::sys::SPA_FORMAT_VIDEO_colorPrimaries,
        spa::sys::SPA_FORMAT_VIDEO_transferFunction,
    ] {
        let source = source_format_pod_fields(
                spa::param::video::VideoFormat::RGBA_F16,
                Some(full),
                Some(omit),
            )?;
        for reverse in [false, true] {
            for offer in &offers {
                let result = native_filter(&source, offer, reverse)?;
                ensure!(
                    result.is_none(),
                    "Native filtering accepted a missing mandatory source property {omit}"
                );
            }
        }
    }
    Ok(())
}

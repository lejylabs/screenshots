//! Actual private-engine boundaries for the editor's opt-in runtime refusal.
use crate::{Buffer, Direction, Font, Script, ShaperFont};

fn buffer() -> Buffer {
    let mut buffer = Buffer::new();
    buffer.push_str("AV");
    buffer.set_direction(Direction::LeftToRight);
    buffer.set_script(Some(Script::LATIN));
    for (info, glyph) in buffer.info.iter_mut().zip([4, 115]) {
        info.glyph_id = glyph;
        info.mask = !0;
    }
    buffer.clear_positions();
    buffer
}

#[test]
fn runtime_ot_zero_only_refuses_when_a_required_recursion_is_skipped() {
    use crate::ot::{
        apply::{apply_lookup, ApplyContext},
        layout::LayoutTableKind,
    };
    use read_fonts::tables::layout::SequenceLookupRecord;
    let bytes = include_bytes!("../../cosmic-text/fonts/FiraMono-Medium.ttf").to_vec();
    let font = Font::new(bytes, 0).unwrap();
    let shaper = ShaperFont::new(&font);
    let lookup = SequenceLookupRecord {
        sequence_index: 0.into(),
        lookup_list_index: 0.into(),
    };
    for (strict, required) in [(true, false), (true, true), (false, true)] {
        let mut buffer = buffer();
        buffer.max_ops = 0;
        buffer.set_fail_on_runtime_budget_exhaustion(strict);
        let mut ctx = ApplyContext::new(
            LayoutTableKind::Gpos,
            shaper.layout(),
            shaper.scale(),
            &mut buffer,
            #[cfg(feature = "tracing")]
            &shaper,
        );
        ctx.match_positions[0] = 0;
        apply_lookup(
            &mut ctx,
            0,
            0,
            if required {
                core::slice::from_ref(&lookup)
            } else {
                &[]
            },
        );
        assert_eq!(buffer.allocation_successful(), !(strict && required));
    }
}

#[test]
fn runtime_budget_failure_survives_leave_clear_retains_option_and_reset_disables_it() {
    let mut buffer = Buffer::new();
    buffer.set_fail_on_runtime_budget_exhaustion(true);
    assert!(buffer.fail_runtime_budget());
    buffer.leave();
    assert!(!buffer.allocation_successful());
    buffer.clear();
    assert!(buffer.allocation_successful());
    assert!(buffer.fail_runtime_budget());
    assert!(!buffer.allocation_successful());
    buffer.reset();
    assert!(!buffer.fail_runtime_budget());
    assert!(buffer.allocation_successful());
}

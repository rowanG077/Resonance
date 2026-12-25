//! Two passes reveal the reward table. The first three entries open in the
//! middle, then move left as the second column fades into place.
use super::*;

const TOP: f32 = 20.;
const ROW_STEP: f32 = 36.;
// The third row's glow extends 32 units below its origin.
pub(super) const BOTTOM: f32 = TOP + 2. * ROW_STEP + 32.;

pub(super) fn draw(
    state: &Results,
    age: f32,
    art: &Art,
    bars: &mut Batch,
    lettering: &mut Batch,
    shine: &mut Batch,
) -> Result<()> {
    let model = &state.model;
    let font = &art.font;
    let [red, blue, _] = art.result_colors;
    let captions = &art.captions;
    let [maximum, hits] = &captions.maximum_combo;
    let ticks = model.combat_ticks;
    let grade = state.grade.unsigned_abs();
    let left = [
        (
            model.rewards.experience != 0,
            format!("{:6}{:7}", captions.experience, state.experience()),
        ),
        (
            model.rewards.combo_experience != 0,
            format!("{:6}+{:6}", captions.bonus, state.remaining_bonus),
        ),
        (
            model.maximum_combo >= 2,
            format!("{maximum:4} {:4} {hits}", model.maximum_combo),
        ),
    ];
    let right = [
        (
            model.rewards.gald != 0,
            format!("{:6}{:8}", captions.gald, model.rewards.gald),
        ),
        (
            true,
            format!(
                "{:5} {:02}'{:02}\"{:02}",
                captions.time,
                ticks / 3600 % 100,
                ticks / 60 % 60,
                ticks % 60 * 100 / 60
            ),
        ),
        (
            true,
            format!(
                "{:8}{}{:2}{}{:02}",
                captions.grade,
                if state.grade < 0 { '-' } else { '+' },
                grade / 100,
                captions.decimal_separator,
                grade % 100
            ),
        ),
    ];

    let viewport = [320. - state.slide_width / 2., 320. + state.slide_width / 2.];
    for (row, ((show_left, lhs), (show_right, rhs))) in left.into_iter().zip(right).enumerate() {
        let row = row as f32;
        let y = TOP + ROW_STEP * row;
        let opening = (age - 20. - 15. * row).max(0.);
        let width = 16. * opening;
        if width > 0. {
            party::backdrop(
                bars,
                [
                    (320. - width).max(viewport[0] - 4.),
                    y + 10.,
                    (320. + width).min(viewport[1] + 4.),
                    y + 30.,
                ],
                [[32, 32, 96, 160]; 4],
                4.,
                0.,
            );
        }
        if show_left {
            let shift = (12. * (age - 78. - 6. * row)).clamp(0., 140.);
            stat_text(lettering, font, &lhs, [196. - shift, y], red, opening * 16.)?;
            if opening > 0. {
                glow(shine, [320. - width, 320. + width], y - 8., viewport);
            }
        }
        if show_right {
            let closing = (age - 70. - 15. * row).max(0.);
            let travel = 28. * closing;
            stat_text(
                lettering,
                font,
                &rhs,
                [328., y],
                blue,
                (closing - 15.) * 16.,
            )?;
            if closing > 0. {
                glow(shine, [-192. + travel, 1104. - travel], y - 8., viewport);
            }
        }
    }
    Ok(())
}

fn stat_text(
    batch: &mut Batch,
    font: &BitmapFont,
    text: &str,
    [x, y]: [f32; 2],
    colors: [[u8; 4]; 2],
    alpha: f32,
) -> Result<()> {
    let alpha = alpha.clamp(0., 255.) as u8;
    if alpha == 0 {
        return Ok(());
    }
    let shadow = [[32, 32, 32, alpha / 2 + 32], [0, 0, 0, alpha / 2 + 32]];
    let colors = colors.map(|[r, g, b, _]| [r, g, b, alpha]);
    let scale = text::fit_columns(text, 14);
    text::italic(
        batch,
        font,
        text,
        [x, y + 10.],
        [20. * scale, 16.],
        18. * scale,
        40.,
        shadow,
    )?;
    text::italic(
        batch,
        font,
        text,
        [x, y],
        [20. * scale, 28.],
        18. * scale,
        14.,
        colors,
    )
}

fn glow(batch: &mut Batch, centers: [f32; 2], y: f32, viewport: [f32; 2]) {
    for center in centers {
        for (start, end, left, right) in [
            (center - 224., center, 0, 255),
            (center, center + 224., 255, 0),
        ] {
            if end <= viewport[0] || start >= viewport[1] {
                continue;
            }
            let color = |alpha| [128, 128, 128, alpha];
            party::slanted_quad(
                batch,
                [start, y, end, y + 40.],
                [0.5; 4],
                0.,
                [color(left), color(right), color(left), color(right)],
            );
        }
    }
}

//! 告示の壁と筋かいを、重ねて倍率を足してよい組み合わせ(昭56建告1100号 別表第十一〜第十三)

use bd_model::wall::Clause::{self, *};

/// 第一第二号から第六号までの面材
const BOARD: &[Clause] = &[Sheathing, BattenedSheathing];
/// 別表第一(一)項
const PLAIN: &[Clause] = &[WoodLath, PlainMudWall];
/// 別表第一(二)項〜(六)項の筋かい
const BRACE: &[Clause] = &[Brace, HeavyBrace];
/// 第一第七号か第十号
const MUD_OR_LATTICE: &[Clause] = &[MudWall, Lattice];
/// 別表第一(一)項の土塗壁か、軽い筋かい
const MUD_OR_LIGHT_BRACE: &[Clause] = &[PlainMudWall, Brace];
/// 第一第二号か第三号の面材か、別表第一(一)項の木ずり
const OUTER: &[Clause] = &[Sheathing, WoodLath];

/// 表の行。1つの枠に、並べた区分のどれか1つが入る。別表第一(二)項の木ずりの両面は、
/// 片面ずつの2つの枠で表す
const LISTED: &[&[&[Clause]]] = &[
    // 別表第一(二)項
    &[&[WoodLath], &[WoodLath]],
    // 別表第十一(一)項
    &[BOARD, BOARD],
    &[BOARD, &[DropInBoards]],
    &[BOARD, PLAIN],
    &[BOARD, BRACE],
    // 同(二)項
    &[OUTER, MUD_OR_LATTICE],
    &[&[WoodLath], &[WoodLath], MUD_OR_LATTICE],
    // 同(三)項
    &[&[DropInBoards], PLAIN],
    &[&[DropInBoards], &[WoodLath], &[WoodLath]],
    &[&[DropInBoards], &[Brace]],
    // 同(四)項
    &[PLAIN, BRACE],
    &[&[WoodLath], &[WoodLath], BRACE],
    // 別表第十二(一)項
    &[BOARD, PLAIN, BRACE],
    // 同(二)項
    &[&[Sheathing], &[WoodLath], &[DropInBoards]],
    // 同(三)項
    &[BOARD, BOARD, &[DropInBoards, Brace, HeavyBrace]],
    // 同(四)項
    &[&[Sheathing], OUTER, MUD_OR_LATTICE],
    // 同(五)項
    &[OUTER, &[DropInBoards], MUD_OR_LIGHT_BRACE],
    &[&[WoodLath], &[WoodLath], &[DropInBoards], MUD_OR_LIGHT_BRACE],
    // 別表第十三
    &[&[Sheathing], MUD_OR_LATTICE, &[DropInBoards], MUD_OR_LIGHT_BRACE],
];

/// 2つ以上の区分の重なりが、表にあるか
pub fn is_listed(clauses: &[Clause]) -> bool {
    LISTED.iter().any(|row| {
        let slots: Vec<Vec<Clause>> = row.iter().map(|slot| slot.to_vec()).collect();
        crate::matches(&slots, clauses)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_tables() {
        for (clauses, expected) in [
            // 面材の両面と筋かい
            (&[Sheathing, BattenedSheathing, HeavyBrace][..], true),
            (&[BattenedSheathing, PlainMudWall, Brace], true),
            (&[Sheathing, Sheathing, MudWall], true),
            (&[Sheathing, MudWall], true),
            (&[WoodLath, WoodLath, HeavyBrace], true),
            (&[WoodLath, Lattice, WoodLath], true),
            (&[DropInBoards, Brace], true),
            (&[Brace, DropInBoards, MudWall, Sheathing], true),
            // 受材か貫に張る面材は、第七号の土塗壁、格子壁と併用できない
            (&[BattenedSheathing, MudWall], false),
            (&[Sheathing, BattenedSheathing, Lattice], false),
            // 土塗壁と格子壁は、筋かいだけとは併用できない
            (&[MudWall, Brace], false),
            (&[Sheathing, MudWall, Brace], false),
            (&[Lattice, MudWall], false),
            // 落とし込み板と併用できない筋かい
            (&[DropInBoards, HeavyBrace], false),
            (&[Sheathing, DropInBoards, HeavyBrace], false),
            (&[PlainMudWall, WoodLath], false),
            (&[Sheathing, WoodLath, WoodLath], false),
            (&[Alone, Sheathing], false),
        ] {
            assert_eq!(is_listed(clauses), expected, "{clauses:?}");
        }
    }
}

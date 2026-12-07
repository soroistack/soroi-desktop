//! Browsers put a table part that is not a row or a cell into an anonymous row and cell.
//! Blitz skips such parts, so it hides content that mail templates often have: a `<td>` with
//! `display: block` (a title row) or columns that stack on narrow screens. This module adds
//! real `<tr>` and `<td>` wrappers where a browser would make anonymous ones.

use blitz_dom::{Attribute, BaseDocument, NodeId, QualName, local_name, ns};
use style::values::specified::box_::{DisplayInside, DisplayOutside};

/// What a child of a table part is, for the wrapping rules.
#[derive(PartialEq)]
enum Kind {
    /// It has a box in the table: a row, cell, group, column or caption.
    Table,
    /// It has no box: `display: none`, or a text node.
    Skip,
    /// A browser would wrap it.
    Stray,
}

/// Wraps stray children of rows, row groups and tables. Call it after the styles are
/// resolved, then resolve again. The document needs `incremental: Some(false)`, because
/// incremental layout does not see the new cells. Returns true when it changed the page.
pub fn wrap_stray_parts(d: &mut BaseDocument) -> bool {
    // The stray children that share one wrapper, and whether the wrapper needs a row too.
    let mut runs: Vec<(Vec<NodeId>, bool)> = Vec::new();
    for (id, node) in d.tree().iter() {
        let Some(inside) = node.primary_styles().map(|s| s.get_box().slow_clone_display().inside()) else { continue };
        let in_row = match inside {
            DisplayInside::TableRow => true,
            DisplayInside::Table
            | DisplayInside::TableRowGroup
            | DisplayInside::TableHeaderGroup
            | DisplayInside::TableFooterGroup => false,
            _ => continue,
        };
        let mut run = Vec::new();
        for &child in &d.tree()[id].children {
            match kind(d, child, in_row) {
                Kind::Stray => run.push(child),
                Kind::Skip => {}
                Kind::Table => {
                    if !run.is_empty() {
                        runs.push((std::mem::take(&mut run), !in_row));
                    }
                }
            }
        }
        if !run.is_empty() {
            runs.push((run, !in_row));
        }
    }
    if runs.is_empty() {
        return false;
    }
    let mut m = d.mutate();
    for (run, needs_row) in runs {
        let style = Attribute { name: QualName::new(None, ns!(), local_name!("style")), value: "padding:0".into() };
        let cell = m.create_element(QualName::new(None, ns!(html), local_name!("td")), vec![style]);
        let outer = if needs_row {
            let row = m.create_element(QualName::new(None, ns!(html), local_name!("tr")), Vec::new());
            m.append_children(row, &[cell]);
            row
        } else {
            cell
        };
        m.insert_nodes_before(run[0], &[outer]);
        m.append_children(cell, &run);
    }
    true
}

fn kind(d: &BaseDocument, id: NodeId, in_row: bool) -> Kind {
    let node = &d.tree()[id];
    if !node.is_element() {
        return Kind::Skip;
    }
    let Some(display) = node.primary_styles().map(|s| s.get_box().slow_clone_display()) else { return Kind::Skip };
    if display.outside() == DisplayOutside::None {
        return Kind::Skip;
    }
    if display.outside() == DisplayOutside::TableCaption {
        return Kind::Table;
    }
    let fits = match display.inside() {
        DisplayInside::TableCell | DisplayInside::Contents => true,
        DisplayInside::TableRow
        | DisplayInside::TableRowGroup
        | DisplayInside::TableHeaderGroup
        | DisplayInside::TableFooterGroup
        | DisplayInside::TableColumn
        | DisplayInside::TableColumnGroup => !in_row,
        _ => false,
    };
    if fits { Kind::Table } else { Kind::Stray }
}

#[cfg(test)]
mod tests {
    use blitz_dom::DocumentConfig;
    use blitz_html::HtmlDocument;
    use blitz_traits::shell::{ColorScheme, Viewport};

    /// The height of the element with the given id after layout.
    fn height(html: &str, id: &str) -> f32 {
        let mut d = HtmlDocument::from_html(
            html,
            DocumentConfig {
                viewport: Some(Viewport::new(600, 800, 1.0, ColorScheme::Light)),
                incremental: Some(false),
                ..Default::default()
            },
        );
        d.resolve(0.0);
        if super::wrap_stray_parts(&mut d) {
            d.resolve(0.0);
        }
        let node = d.query_selector(&format!("#{id}")).unwrap().unwrap();
        d.get_node(node).unwrap().final_layout().size.height
    }

    #[test]
    fn shows_a_block_cell() {
        let html = r#"<table><tr><td style="display:block;margin-top:24px"><h1 id="t">Title</h1></td></tr></table>"#;
        assert!(height(html, "t") > 10.0);
    }

    #[test]
    fn shows_a_block_row_and_stacked_cells() {
        let row = r#"<table><tr style="display:block"><td><p id="r">Row</p></td></tr></table>"#;
        assert!(height(row, "r") > 10.0);
        let stack = r#"<table><tr><td style="display:block"><p id="a">A</p></td><td style="display:block"><p id="b">B</p></td></tr></table>"#;
        assert!(height(stack, "a") > 10.0 && height(stack, "b") > 10.0);
    }

    #[test]
    fn keeps_hidden_cells_hidden() {
        let html = r#"<table><tr><td style="display:none"><p id="h">Hidden</p></td><td>Shown</td></tr></table>"#;
        assert_eq!(height(html, "h"), 0.0);
    }
}

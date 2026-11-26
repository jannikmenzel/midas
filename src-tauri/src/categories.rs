use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::util::{required, slugify};

#[derive(Debug, Serialize)]
pub struct Category {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub color: String,
    pub builtin: bool,
    pub transaction_count: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CategoryInput {
    pub id: Option<String>,
    pub parent_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub color: String,
}

pub fn list_categories(conn: &Connection) -> AppResult<Vec<Category>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.parent_id, c.name, c.kind, c.color, c.builtin,
                (SELECT COUNT(*) FROM transactions t WHERE t.category_id = c.id)
         FROM categories c
         LEFT JOIN categories p ON p.id = c.parent_id
         ORDER BY CASE COALESCE(p.kind, c.kind) WHEN 'expense' THEN 0 WHEN 'income' THEN 1 ELSE 2 END,
                  COALESCE(p.sort, c.sort), COALESCE(p.name, c.name), c.parent_id IS NOT NULL, c.sort, c.name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Category {
            id: r.get(0)?,
            parent_id: r.get(1)?,
            name: r.get(2)?,
            kind: r.get(3)?,
            color: r.get(4)?,
            builtin: r.get(5)?,
            transaction_count: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn check_kind(kind: &str) -> AppResult<()> {
    match kind {
        "expense" | "income" | "transfer" => Ok(()),
        _ => Err(msg(tr!(
            "Unknown category type: {kind}",
            "Unbekannte Kategorieart: {kind}"
        ))),
    }
}

pub fn save_category(conn: &Connection, input: CategoryInput) -> AppResult<String> {
    let name = required(&input.name, &tr!("Name", "Name"))?;
    check_kind(&input.kind)?;
    let parent = input.parent_id.filter(|p| !p.is_empty());
    let mut kind = input.kind.clone();
    if let Some(parent) = &parent {
        if let Some(id) = &input.id {
            let children: i64 = conn.query_row(
                "SELECT COUNT(*) FROM categories WHERE parent_id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            if children > 0 {
                return Err(msg(tr!(
                    "A category with subcategories cannot become a subcategory",
                    "Eine Kategorie mit Unterkategorien kann keine Unterkategorie werden"
                )));
            }
        }
        if let Some(parent_kind) = conn
            .query_row(
                "SELECT kind FROM categories WHERE id = ?1",
                params![parent],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            kind = parent_kind;
        }
        let grand: Option<Option<String>> = conn
            .query_row(
                "SELECT parent_id FROM categories WHERE id = ?1",
                params![parent],
                |r| r.get(0),
            )
            .optional()?;
        match grand {
            None => {
                return Err(msg(tr!(
                    "Parent category not found",
                    "Oberkategorie nicht gefunden"
                )))
            }
            Some(Some(_)) => {
                return Err(msg(tr!(
                    "Categories can only have two levels",
                    "Kategorien haben höchstens zwei Ebenen"
                )))
            }
            Some(None) => {}
        }
        if input.id.as_deref() == Some(parent.as_str()) {
            return Err(msg(tr!(
                "A category cannot be its own parent",
                "Eine Kategorie kann nicht ihre eigene Oberkategorie sein"
            )));
        }
    }
    if let Some(id) = input.id {
        let renamed: Option<String> = conn
            .query_row(
                "SELECT name FROM categories WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        let builtin_kept = renamed.as_deref() == Some(name.as_str());
        conn.execute(
            "UPDATE categories SET parent_id = ?2, name = ?3, kind = ?4, color = ?5, builtin = builtin AND ?6 WHERE id = ?1",
            params![id, parent, name, kind, input.color, builtin_kept],
        )?;
        conn.execute(
            "UPDATE categories SET kind = ?2 WHERE parent_id = ?1",
            params![id, kind],
        )?;
        return Ok(id);
    }
    let base = Some(slugify(&name))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "category".into());
    let mut id = base.clone();
    let mut n = 2;
    while conn
        .query_row(
            "SELECT 1 FROM categories WHERE id = ?1",
            params![id],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
    {
        id = format!("{base}-{n}");
        n += 1;
    }
    conn.execute(
        "INSERT INTO categories (id, parent_id, name, kind, color, sort)
         VALUES (?1, ?2, ?3, ?4, ?5, (SELECT COALESCE(MAX(sort), 0) + 1 FROM categories WHERE parent_id IS ?2))",
        params![id, parent, name, kind, input.color],
    )?;
    Ok(id)
}

pub fn delete_category(conn: &Connection, id: String) -> AppResult<()> {
    if id == "transfer" {
        return Err(msg(tr!(
            "Midas needs the transfer category for transfers between your accounts",
            "Midas braucht die Kategorie Umbuchung für Umbuchungen zwischen deinen Konten"
        )));
    }
    let children: i64 = conn.query_row(
        "SELECT COUNT(*) FROM categories WHERE parent_id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    if children > 0 {
        return Err(msg(tr!(
            "Delete or move its subcategories first",
            "Lösche oder verschiebe zuerst die Unterkategorien"
        )));
    }
    conn.execute("DELETE FROM categories WHERE id = ?1", params![id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn input(name: &str, parent: Option<&str>) -> CategoryInput {
        CategoryInput {
            id: None,
            parent_id: parent.map(String::from),
            name: name.into(),
            kind: "expense".into(),
            color: "#111".into(),
        }
    }

    #[test]
    fn children_follow_their_parent_in_the_list() {
        let conn = open_in_memory();
        let list = list_categories(&conn).unwrap();
        let housing = list.iter().position(|c| c.id == "housing").unwrap();
        assert_eq!(list[housing + 1].parent_id.as_deref(), Some("housing"));
        assert_eq!(list[0].kind, "expense");
        assert_eq!(list.last().unwrap().kind, "transfer");
    }

    #[test]
    fn creates_unique_slugs() {
        let conn = open_in_memory();
        assert_eq!(
            save_category(&conn, input("Haustiere Extra", None)).unwrap(),
            "haustiere-extra"
        );
        assert_eq!(
            save_category(&conn, input("Haustiere Extra", None)).unwrap(),
            "haustiere-extra-2"
        );
    }

    #[test]
    fn rejects_third_level() {
        let conn = open_in_memory();
        assert!(save_category(&conn, input("Kaltmiete", Some("rent"))).is_err());
        assert!(save_category(&conn, input("Garage", Some("housing"))).is_ok());
    }

    #[test]
    fn renaming_a_builtin_clears_the_flag() {
        let conn = open_in_memory();
        let mut i = input("Miete & Nebenkosten", None);
        i.id = Some("rent".into());
        i.parent_id = Some("housing".into());
        save_category(&conn, i).unwrap();
        let rent = list_categories(&conn)
            .unwrap()
            .into_iter()
            .find(|c| c.id == "rent")
            .unwrap();
        assert!(!rent.builtin);
        assert_eq!(rent.name, "Miete & Nebenkosten");
    }
}

#[cfg(test)]
mod regression {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn transfer_and_parents_with_children_cannot_be_deleted() {
        let conn = open_in_memory();
        assert!(delete_category(&conn, "transfer".into()).is_err());
        assert!(delete_category(&conn, "housing".into()).is_err());
        assert!(delete_category(&conn, "rent".into()).is_ok());
    }

    #[test]
    fn subcategories_take_the_parent_kind_and_parents_stay_on_top() {
        let conn = open_in_memory();
        let id = save_category(
            &conn,
            CategoryInput {
                id: None,
                parent_id: Some("housing".into()),
                name: "Garage".into(),
                kind: "income".into(),
                color: "#111".into(),
            },
        )
        .unwrap();
        let garage = list_categories(&conn)
            .unwrap()
            .into_iter()
            .find(|c| c.id == id)
            .unwrap();
        assert_eq!(garage.kind, "expense");
        let moved = CategoryInput {
            id: Some("housing".into()),
            parent_id: Some("food".into()),
            name: "Housing".into(),
            kind: "expense".into(),
            color: "#111".into(),
        };
        assert!(save_category(&conn, moved).is_err());
    }
}

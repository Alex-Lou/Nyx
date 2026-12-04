//! Tests des adresses (schéma v4) : migration, CRUD, fusion « dernier
//! écrivain gagne » entre deux coffres (sans réseau).

use super::*;
use std::path::PathBuf;

struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("nyx_vault_addr_{}_{}.db", std::process::id(), name));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", p.display()));
        }
        Self(p)
    }
    fn open(&self) -> Vault {
        Vault::open(&self.0, "pw").expect("open")
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", self.0.display()));
        }
    }
}

fn maison() -> Address {
    Address {
        label: "Maison".into(),
        name: "Alex Martin".into(),
        street: "12 rue des Lilas\nBât. B".into(),
        postal_code: "75011".into(),
        city: "Paris".into(),
        country: "France".into(),
        phone: "+33 6 00 00 00 00".into(),
        email: "alex@example.org".into(),
        ..Address::default()
    }
}

fn transfer(from: &Vault, to: &Vault) -> ApplyStats {
    let mut total = ApplyStats::default();
    for t in Table::ALL {
        let w = to.sync_watermark(from.device_id(), t).unwrap();
        let batch = from.sync_changes(t, w, 1000).unwrap();
        let Some(upto) = batch.last().map(|c| c.local_hlc) else { continue };
        let recs: Vec<Record> = batch.into_iter().map(|c| c.record).collect();
        let s = to.sync_apply(&recs, Some((from.device_id(), t, upto))).unwrap();
        total.applied += s.applied;
        total.skipped += s.skipped;
        total.rejected += s.rejected;
    }
    total
}

fn records(v: &Vault) -> Vec<Record> {
    let mut r: Vec<Record> =
        v.sync_changes(Table::Addresses, 0, usize::MAX).unwrap().into_iter().map(|c| c.record).collect();
    r.sort_by(|a, b| a.uuid.cmp(&b.uuid));
    r
}

#[test]
fn migration_v3_vers_v4_ajoute_la_table_sans_toucher_au_reste() -> Result<()> {
    let tmp = Tmp::new("mig4");
    {
        let v = tmp.open();
        v.add_password(&Password::new("a.org", "u", "p"))?;
        // Simule un coffre v3 : table des adresses absente.
        v.conn.execute_batch("DROP TABLE addresses; PRAGMA user_version = 3;")?;
    }
    let v = tmp.open();
    let version: i64 = v.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    assert!(version >= 4);
    assert!(v.list_addresses()?.is_empty());
    assert_eq!(v.passwords_for("a.org")?[0].password, "p", "données existantes intactes");
    let uuid = v.save_address(&maison())?;
    assert_eq!(v.address(&uuid)?.unwrap().city, "Paris");
    Ok(())
}

#[test]
fn coffre_plus_recent_lisible_par_l_ancienne_boucle() -> Result<()> {
    // Un user_version supérieur à LATEST ne déclenche aucune migration.
    let tmp = Tmp::new("future");
    {
        let v = tmp.open();
        v.save_address(&maison())?;
        v.conn.execute_batch("PRAGMA user_version = 99;")?;
    }
    let v = tmp.open();
    assert_eq!(v.list_addresses()?.len(), 1);
    Ok(())
}

#[test]
fn crud_normalise_et_pierre_tombale() -> Result<()> {
    let tmp = Tmp::new("crud");
    let v = tmp.open();
    assert!(v.save_address(&Address { label: "vide".into(), ..Address::default() }).is_err());
    let mut a = maison();
    a.street = "  12 rue des Lilas \r\n\n Bât. B  ".into();
    a.city = " Paris\u{0007} ".into();
    let uuid = v.save_address(&a)?;
    let got = v.address(&uuid)?.unwrap();
    assert_eq!(got.street, "12 rue des Lilas\nBât. B");
    assert_eq!(got.city, "Paris");
    assert!(!got.created_at.is_empty());
    let r0 = records(&v).remove(0);

    let mut edit = got.clone();
    edit.label = "Appartement".into();
    assert_eq!(v.save_address(&edit)?, uuid);
    let r1 = records(&v).remove(0);
    assert_eq!(r0.uuid, r1.uuid);
    assert!(r1.updated_at > r0.updated_at);
    assert_eq!(v.list_addresses()?[0].label, "Appartement");

    assert!(v.save_address(&Address { uuid: "inconnu".into(), ..maison() }).is_err());
    assert!(v.delete_address(&uuid)?);
    assert!(!v.delete_address(&uuid)?, "déjà supprimée");
    assert!(v.list_addresses()?.is_empty());
    assert!(v.address(&uuid)?.is_none());
    let r2 = records(&v).remove(0);
    assert!(r2.deleted && r2.updated_at > r1.updated_at);
    assert_eq!(r2.data, r2.data.blanked(), "contenu effacé de la pierre tombale");
    // Modifier une adresse supprimée : refusé.
    assert!(v.save_address(&edit).is_err());
    Ok(())
}

#[test]
fn meme_lieu_ignore_casse_espaces_et_etiquette() {
    let a = maison();
    let mut b = maison();
    b.label = "Autre".into();
    b.street = "12  RUE des lilas\nbât. b".into();
    assert!(a.same_place(&b));
    b.postal_code = "75012".into();
    assert!(!a.same_place(&b));
}

#[test]
fn fusion_ajout_edition_concurrente_et_suppression() -> Result<()> {
    let (ta, tb) = (Tmp::new("m_a"), Tmp::new("m_b"));
    let (a, b) = (ta.open(), tb.open());
    let uuid = a.save_address(&maison())?;
    b.save_address(&Address { label: "Travail".into(), city: "Lyon".into(), ..Address::default() })?;
    transfer(&a, &b);
    transfer(&b, &a);
    assert_eq!(a.list_addresses()?.len(), 2);
    assert_eq!(records(&a), records(&b));

    // Édition concurrente : la plus récente gagne des deux côtés.
    let mut ea = a.address(&uuid)?.unwrap();
    ea.phone = "01".into();
    a.save_address(&ea)?;
    std::thread::sleep(std::time::Duration::from_millis(2));
    let mut eb = b.address(&uuid)?.unwrap();
    eb.phone = "02".into();
    b.save_address(&eb)?;
    transfer(&a, &b);
    transfer(&b, &a);
    assert_eq!(a.address(&uuid)?.unwrap().phone, "02");
    assert_eq!(b.address(&uuid)?.unwrap().phone, "02");
    assert_eq!(records(&a), records(&b));

    // Suppression plus récente : propagée, contenu effacé chez le pair.
    std::thread::sleep(std::time::Duration::from_millis(2));
    a.delete_address(&uuid)?;
    transfer(&a, &b);
    assert!(b.address(&uuid)?.is_none());
    assert_eq!(b.list_addresses()?.len(), 1);
    assert_eq!(records(&a), records(&b));

    // Une édition plus ANCIENNE arrivant après la suppression est ignorée.
    let mut stale = records(&b).into_iter().find(|r| r.uuid == uuid).unwrap();
    stale.deleted = false;
    stale.updated_at -= 1;
    stale.data = RecordData::Address {
        label: "zombie".into(),
        name: String::new(),
        street: "1 rue X".into(),
        postal_code: String::new(),
        city: String::new(),
        country: String::new(),
        phone: String::new(),
        email: String::new(),
        created_at: String::new(),
    };
    assert_eq!(b.sync_apply(&[stale], None)?.skipped, 1);
    assert!(b.address(&uuid)?.is_none());

    // Rejouer : idempotent.
    assert_eq!(transfer(&a, &b).applied, 0);
    Ok(())
}

#[test]
fn adresse_recue_avec_pierre_tombale_non_vide_est_effacee() -> Result<()> {
    // Un pair malveillant envoie une « suppression » avec du contenu : on
    // n'en garde rien.
    let tmp = Tmp::new("tomb");
    let v = tmp.open();
    let r = Record {
        uuid: "0123456789abcdef0123456789abcdef".into(),
        updated_at: hlc::from_millis(hlc::now_millis()),
        deleted: true,
        origin_device: "peer".into(),
        data: RecordData::Address {
            label: "L".into(),
            name: "N".into(),
            street: "S".into(),
            postal_code: "P".into(),
            city: "C".into(),
            country: "F".into(),
            phone: "T".into(),
            email: "E".into(),
            created_at: "D".into(),
        },
    };
    assert_eq!(v.sync_apply(&[r], None)?.applied, 1);
    let stored = records(&v).remove(0);
    assert!(stored.deleted);
    assert_eq!(stored.data, stored.data.blanked());
    Ok(())
}

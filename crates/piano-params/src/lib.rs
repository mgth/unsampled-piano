//! Every parameter of the instrument, named by its field path in the preset
//! ("damper.fall_time", "room.size[0]"), read from the model's serde form:
//! a field added to [`PianoModel`] becomes a parameter without being listed
//! here. The path is the stable name used by presets, the interface, MIDI
//! learn and host automation (whose numeric id is [`param_id`]).
//!
//! A parameter is either live ([`LiveParam`]: sent to the engine as an
//! event while playing) or needs the instrument rebuilt.

mod control;
mod help;
mod meta;
pub mod midi;

use std::collections::HashMap;

use piano_core::mics::{Mic, Mics, MAX_MICS};
use piano_core::params::PianoModel;
pub use piano_core::LiveParam;
pub use control::{PianoControl, Status};
pub use help::{help, Help};
pub use meta::Meta;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Float(f64),
    Int(i64),
    Bool(bool),
}

impl Value {
    pub fn as_f64(self) -> f64 {
        match self {
            Value::Float(v) => v,
            Value::Int(v) => v as f64,
            Value::Bool(v) => v as u8 as f64,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Applied by the running engine ([`piano_core::Event::Param`]).
    Live(LiveParam),
    /// Shapes the precomputed instrument: changing it rebuilds it.
    Rebuild,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub path: String,
    pub id: u32,
    pub kind: Kind,
    /// Value in the default instrument.
    pub default: Value,
    pub meta: Meta,
}

impl Param {
    /// First path segment ("damper"), or "general" for top-level fields.
    pub fn group(&self) -> &str {
        match self.path.split_once(['.', '[']) {
            Some((g, _)) => g,
            None => "general",
        }
    }
}

/// Stable numeric id of a parameter path (FNV-1a), for plugin hosts.
pub fn param_id(path: &str) -> u32 {
    path.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// All the parameters of the default instrument, sorted by path.
pub struct Registry {
    params: Vec<Param>,
    by_path: HashMap<String, usize>,
    by_id: HashMap<u32, usize>,
}

impl Registry {
    pub fn new() -> Self {
        let mut leaves = Vec::new();
        flatten(&to_toml(&schema()), String::new(), &mut leaves);
        let params: Vec<Param> = leaves
            .into_iter()
            .map(|(path, default)| Param {
                id: param_id(&path),
                kind: LiveParam::from_path(&path).map_or(Kind::Rebuild, Kind::Live),
                meta: Meta::of(&path, default),
                default,
                path,
            })
            .collect();
        let by_path = params.iter().enumerate().map(|(i, p)| (p.path.clone(), i)).collect();
        let by_id = params.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
        Self { params, by_path, by_id }
    }

    pub fn params(&self) -> &[Param] {
        &self.params
    }

    pub fn get(&self, path: &str) -> Option<&Param> {
        self.by_path.get(path).map(|&i| &self.params[i])
    }

    pub fn by_id(&self, id: u32) -> Option<&Param> {
        self.by_id.get(&id).map(|&i| &self.params[i])
    }

    /// Every parameter's value in `model`, indexed like [`Self::params`]
    /// (one serialisation, for displays refreshed every frame).
    pub fn read(&self, model: &PianoModel) -> Vec<Option<Value>> {
        let mut leaves = Vec::new();
        flatten(&to_toml(model), String::new(), &mut leaves);
        let mut values = vec![None; self.params.len()];
        for (path, v) in leaves {
            if let Some(&i) = self.by_path.get(&path) {
                values[i] = Some(v);
            }
        }
        values
    }
}

/// The default model with every optional field present: all the microphone
/// slots, each with its aims, though a preset only writes those it uses.
/// Slots and aims a model does not have read as absent ([`Registry::read`]).
fn schema() -> PianoModel {
    let mut model = PianoModel::default();
    if let Some(sb) = model.soundboard.as_mut() {
        let slots: [Mic; MAX_MICS] = std::array::from_fn(|i| {
            let m = sb.mics.as_slice().get(i).copied().unwrap_or(Mic::DEFAULT);
            Mic { aim: m.aim.or(Some(m.at)), aim_upright: m.aim_upright.or(Some(m.upright)), ..m }
        });
        sb.mics = Mics::new(&slots);
    }
    model
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

/// One of the technician's per-key tables ([`piano_core::params::Technician`]):
/// a deviation from the keyboard's law, 0 the law; relative (+0.1 ten per
/// cent more) or in millimetres, as `unit` says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyTable {
    /// Its field ("voicing"), the path of its help (`technician.voicing`).
    pub name: &'static str,
    pub label: &'static str,
    /// What the deviation moves.
    pub acts_on: &'static str,
    /// "%" for a relative deviation (stored 0.1, shown +10 %), "mm" for a
    /// distance (stored and shown in millimetres).
    pub unit: &'static str,
    /// A technician's plausible range (the interface's slider).
    pub min: f64,
    pub max: f64,
}

impl KeyTable {
    /// A stored value in the unit shown (×100 for "%").
    pub fn shown(&self, v: f64) -> f64 {
        if self.unit == "%" { 100.0 * v } else { v }
    }

    /// A shown value back to what is stored.
    pub fn stored(&self, shown: f64) -> f64 {
        if self.unit == "%" { shown / 100.0 } else { shown }
    }

    /// A value as the interface writes it: "+5.0 %", "−1.0 mm", "0 %".
    pub fn format(&self, v: f64) -> String {
        let x = self.shown(v);
        if x.abs() < 0.05 { format!("0 {}", self.unit) } else { format!("{x:+.1} {}", self.unit) }
    }

    /// "technician.voicing".
    pub fn path(&self) -> String {
        format!("technician.{}", self.name)
    }

    /// The path of one key's value: "technician.voicing[60]", the index
    /// being the MIDI note (21–108), not a position in the preset's list
    /// of pairs. Read and written by [`get`] and [`set`] like any other
    /// path (it needs the instrument rebuilt), though not in the
    /// [`Registry`]: 88 values per table would flood the pages, MIDI
    /// learn and the hosts' automation.
    pub fn key_path(&self, note: u8) -> String {
        format!("technician.{}[{note}]", self.name)
    }

    pub fn table<'a>(&self, model: &'a PianoModel) -> &'a piano_core::params::KeyTable {
        let t = &model.technician;
        match self.name {
            "voicing" => &t.voicing,
            "unison" => &t.unison,
            "strike" => &t.strike,
            _ => &t.blow,
        }
    }

    pub fn table_mut<'a>(&self, model: &'a mut PianoModel) -> &'a mut piano_core::params::KeyTable {
        let t = &mut model.technician;
        match self.name {
            "voicing" => &mut t.voicing,
            "unison" => &mut t.unison,
            "strike" => &mut t.strike,
            _ => &mut t.blow,
        }
    }
}

/// The technician's tables, in the order a technician works: the action's
/// regulation, the strike point, the voicing, the unisons.
pub const KEY_TABLES: &[KeyTable] = &[
    KeyTable { name: "blow", label: "Regulation (hammer speed)", acts_on: "the hammer's speed for the same blow", unit: "%", min: -0.05, max: 0.05 },
    KeyTable { name: "strike", label: "Strike point", acts_on: "the hammer's place along the string", unit: "mm", min: -2.0, max: 2.0 },
    KeyTable { name: "voicing", label: "Voicing (felt hardness)", acts_on: "the felt's hardness", unit: "%", min: -0.5, max: 1.0 },
    KeyTable { name: "unison", label: "Unison width", acts_on: "the detuning of the key's strings", unit: "%", min: -1.0, max: 2.0 },
];

/// "technician.voicing[60]" → (its table, MIDI note 60), on the keyboard.
pub fn key_entry(path: &str) -> Option<(&'static KeyTable, u8)> {
    let (name, note) = path.strip_prefix("technician.")?.strip_suffix(']')?.split_once('[')?;
    let table = KEY_TABLES.iter().find(|t| t.name == name)?;
    let note: u8 = note.parse().ok()?;
    (21..=108).contains(&note).then_some((table, note))
}

/// Value of a parameter in `model`; None if the path does not exist there
/// (unknown, or under a section the model disables, like a `None` soundboard).
pub fn get(model: &PianoModel, path: &str) -> Option<Value> {
    if let Some(p) = LiveParam::from_path(path) {
        return Some(Value::Float(p.get(model)));
    }
    if let Some((t, note)) = key_entry(path) {
        return Some(Value::Float(t.table(model).at(note)));
    }
    let tree = to_toml(model);
    leaf(lookup(&tree, &parse(path)?)?)
}

/// `model` with one parameter changed. The value is converted to the
/// field's type (integers rounded); errors name the path. A value that is
/// not finite (typed "inf", or from a broken controller range) is refused,
/// the model left as it was: no quantity of the piano or of its output is
/// infinite, and a preset holding one would not load again.
pub fn set(model: &PianoModel, path: &str, value: Value) -> Result<PianoModel, String> {
    if !value.as_f64().is_finite() {
        return Err(format!("{path}: {} is not a finite number", value.as_f64()));
    }
    if let Some(p) = LiveParam::from_path(path) {
        let mut m = *model;
        p.set(&mut m, value.as_f64());
        return Ok(m);
    }
    if let Some((t, note)) = key_entry(path) {
        let v = value.as_f64();
        if !piano_core::params::KeyTable::holds(v) {
            return Err(format!("{path}: {v} is not a value the table can hold"));
        }
        let mut m = *model;
        t.table_mut(&mut m).set(note, v);
        return Ok(m);
    }
    let mut tree = to_toml(model);
    let segs = parse(path).ok_or_else(|| format!("{path}: malformed path"))?;
    let slot = lookup_mut(&mut tree, &segs).ok_or_else(|| format!("{path}: no such parameter"))?;
    *slot = match (&*slot, value) {
        (toml::Value::Float(_), v) => toml::Value::Float(v.as_f64()),
        (toml::Value::Integer(_), v) => toml::Value::Integer(v.as_f64().round() as i64),
        (toml::Value::Boolean(_), v) => toml::Value::Boolean(v.as_f64() != 0.0),
        _ => return Err(format!("{path}: not a value")),
    };
    tree.try_into().map_err(|e| format!("{path}: {e}"))
}

fn to_toml(model: &PianoModel) -> toml::Value {
    toml::Value::try_from(model).expect("model serialises")
}

fn leaf(v: &toml::Value) -> Option<Value> {
    match *v {
        toml::Value::Float(x) => Some(Value::Float(x)),
        toml::Value::Integer(x) => Some(Value::Int(x)),
        toml::Value::Boolean(x) => Some(Value::Bool(x)),
        _ => None,
    }
}

fn flatten(v: &toml::Value, path: String, out: &mut Vec<(String, Value)>) {
    match v {
        toml::Value::Table(t) => {
            for (k, v) in t {
                let p = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                flatten(v, p, out);
            }
        }
        toml::Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                flatten(v, format!("{path}[{i}]"), out);
            }
        }
        v => out.extend(leaf(v).map(|x| (path, x))),
    }
}

enum Seg<'a> {
    Key(&'a str),
    Index(usize),
}

/// "a.b[2][1]" → Key(a), Key(b), Index(2), Index(1).
fn parse(path: &str) -> Option<Vec<Seg<'_>>> {
    let mut segs = Vec::new();
    for part in path.split('.') {
        let (key, mut rest) = part.split_at(part.find('[').unwrap_or(part.len()));
        if key.is_empty() {
            return None;
        }
        segs.push(Seg::Key(key));
        while let Some(r) = rest.strip_prefix('[') {
            let (i, r) = r.split_once(']')?;
            segs.push(Seg::Index(i.parse().ok()?));
            rest = r;
        }
        if !rest.is_empty() {
            return None;
        }
    }
    Some(segs)
}

fn lookup<'a>(mut v: &'a toml::Value, segs: &[Seg]) -> Option<&'a toml::Value> {
    for s in segs {
        v = match s {
            Seg::Key(k) => v.as_table()?.get(*k)?,
            Seg::Index(i) => v.as_array()?.get(*i)?,
        };
    }
    Some(v)
}

fn lookup_mut<'a>(mut v: &'a mut toml::Value, segs: &[Seg]) -> Option<&'a mut toml::Value> {
    for s in segs {
        v = match s {
            Seg::Key(k) => v.as_table_mut()?.get_mut(*k)?,
            Seg::Index(i) => v.as_array_mut()?.get_mut(*i)?,
        };
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value that is not finite is refused, whatever the parameter (live,
    /// key table or rebuilt): the model stays loadable (review of #110,
    /// remark 41).
    #[test]
    fn a_value_that_is_not_finite_is_refused() {
        let model = PianoModel::default();
        let paths = [
            "compressor.ratio",
            "compressor.threshold_db",
            "compressor.attack_ms",
            "compressor.release_ms",
            "compressor.makeup_db",
            "limiter_lookahead_ms",
            "output_gain_db",
            "hardness",
        ];
        for path in paths {
            for v in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
                let e = set(&model, path, Value::Float(v)).expect_err(path);
                assert!(e.starts_with(path), "{e}");
            }
            assert!(set(&model, path, Value::Float(2.0)).is_ok(), "{path}");
        }
    }

    #[test]
    fn every_parameter_reads_and_writes() {
        let reg = Registry::new();
        let model = schema();
        assert!(reg.params().len() > 100, "{} parameters", reg.params().len());
        for p in reg.params() {
            assert_eq!(get(&model, &p.path), Some(p.default), "{}", p.path);
            let v = match p.default {
                Value::Float(x) => Value::Float(if x == 0.0 { 0.5 } else { x * 0.75 }),
                Value::Int(x) => Value::Int(x - 1),
                Value::Bool(x) => Value::Bool(!x),
            };
            let m = set(&model, &p.path, v).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(get(&m, &p.path), Some(v), "{}", p.path);
        }
        let values = reg.read(&model);
        assert!(reg.params().iter().zip(&values).all(|(p, v)| *v == Some(p.default)));
    }

    /// A parameter whose default is 0 gets [−1, 1] unless it is given a
    /// range: the top strings' loss coefficient is of the order of 1e-7.
    #[test]
    fn the_top_strings_loss_has_a_usable_range() {
        let reg = Registry::new();
        let p = reg.get("losses.b2_top").expect("losses.b2_top");
        assert_eq!((p.meta.min, p.meta.max, p.meta.log), (0.0, 6.0e-7, false));
        // within b2's own automatic range, a tenth to ten times its default
        let b2 = reg.get("losses.b2").expect("losses.b2");
        assert!((p.meta.max / b2.meta.max - 1.0).abs() < 1e-9, "{} against {}", p.meta.max, b2.meta.max);
    }

    #[test]
    fn ids_are_unique_and_live_params_registered() {
        let reg = Registry::new();
        for p in reg.params() {
            assert_eq!(reg.by_id(p.id).map(|q| &q.path), Some(&p.path), "id collision on {}", p.path);
        }
        for &l in LiveParam::ALL {
            assert_eq!(reg.get(l.path()).map(|p| p.kind), Some(Kind::Live(l)), "{}", l.path());
        }
    }

    #[test]
    fn every_microphone_slot_is_registered() {
        let reg = Registry::new();
        for i in 0..MAX_MICS {
            for field in ["at[2]", "upright[0]", "pattern", "aim[0]", "aim_upright[1]", "gain_db", "pan"] {
                let path = format!("soundboard.mics[{i}].{field}");
                assert!(reg.get(&path).is_some_and(|p| p.meta.curated), "{path}");
            }
        }
        // A slot the set-up does not use reads as absent; added, it is there.
        let mut model = PianoModel::default();
        let at = |r: &Registry, m: &PianoModel| r.params().iter().position(|p| p.path == "soundboard.mics[4].gain_db").and_then(|i| r.read(m)[i]);
        assert_eq!(at(&reg, &model), None);
        assert!(set(&model, "soundboard.mics[4].gain_db", Value::Float(1.0)).is_err());
        model.soundboard.as_mut().unwrap().mics.push(Mic::DEFAULT);
        assert_eq!(at(&reg, &model), Some(Value::Float(0.0)));
        let m = set(&model, "soundboard.mics[4].gain_db", Value::Float(1.0)).unwrap();
        assert_eq!(get(&m, "soundboard.mics[4].gain_db"), Some(Value::Float(1.0)));
    }

    /// A key of a technician's table reads and writes by its MIDI note, the
    /// others staying at the law; the registry does not list them.
    #[test]
    fn the_technicians_keys_read_and_write() {
        let m = PianoModel::default();
        for t in KEY_TABLES {
            assert!(help(&t.path()).is_some(), "{}", t.name);
            assert!(t.min < 0.0 && t.max > 0.0, "{}", t.name);
            let path = t.key_path(60);
            assert_eq!(key_entry(&path).map(|(k, n)| (k.name, n)), Some((t.name, 60)));
            assert_eq!(get(&m, &path), Some(Value::Float(0.0)));
            let e = set(&m, &path, Value::Float(0.125)).unwrap();
            assert_eq!(get(&e, &path), Some(Value::Float(0.125)));
            assert_eq!(t.table(&e).at(60), 0.125);
            assert_eq!(t.table(&e).at(61), 0.0);
            assert!(KEY_TABLES.iter().filter(|o| o.name != t.name).all(|o| o.table(&e).is_flat()));
            assert!(set(&m, &t.key_path(20), Value::Float(0.1)).is_err());
            assert!(set(&m, &t.key_path(109), Value::Float(0.1)).is_err());
        }
        let reg = Registry::new();
        assert!(reg.params().iter().all(|p| !p.path.starts_with("technician.")));
        // Keys set in a model do not show as parameters.
        let e = set(&m, "technician.blow[30]", Value::Float(0.05)).unwrap();
        assert_eq!(reg.read(&e), reg.read(&m));
    }

    #[test]
    fn paths_and_errors() {
        let reg = Registry::new();
        assert!(reg.get("room.size[0]").is_some());
        assert_eq!(reg.get("damper.fall_time").map(|p| p.group()), Some("damper"));
        assert_eq!(reg.get("hardness").map(|p| p.group()), Some("general"));
        let m = PianoModel::default();
        assert!(set(&m, "damper.nope", Value::Float(1.0)).is_err());
        assert!(set(&m, "damper", Value::Float(1.0)).is_err());
        assert!(get(&m, "room.size[9]").is_none());
        let off = PianoModel { soundboard: None, ..m };
        assert!(get(&off, "soundboard.loss_factor").is_none());
    }
}

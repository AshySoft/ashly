use std::iter;
use std::rc::Rc;

use crate::error::ErrorKind;
use crate::mappings;
use crate::modules;
use crate::printer::culprit;
use crate::value::{Owned, Symbol, Value, dismantle, unshare};

#[derive(PartialEq, Eq)]
pub(crate) struct Type {
    pub(crate) name: Symbol,
    pub(crate) fields: Box<[Symbol]>,
}

#[derive(Clone)]
pub struct Record {
    pub(crate) made_as: Rc<Type>,
    pub(crate) values: Box<[Value]>,
}

impl Type {
    pub(crate) fn shown(&self) -> &str {
        modules::plain_part(self.name.name())
    }

    fn place(&self, field: &Value) -> Option<usize> {
        let Value::Symbol(name) = field else { return None };
        self.fields.iter().position(|field| field == name)
    }

    fn placed(&self, field: &Value) -> Result<usize, ErrorKind> {
        self.place(field).ok_or_else(|| ErrorKind::NoKey(culprit(field)))
    }
}

impl Record {
    pub(crate) fn has(&self, field: &Value) -> bool {
        self.made_as.place(field).is_some()
    }

    pub(crate) fn get(&self, field: &Value) -> Result<Value, ErrorKind> {
        Ok(self.values[self.made_as.placed(field)?].clone())
    }

    pub(crate) fn get_each(&self, fields: &[Value]) -> Result<Value, ErrorKind> {
        let values: Vec<Value> = fields.iter().map(|field| self.get(field)).collect::<Result<_, _>>()?;
        Ok(Value::list(&values))
    }

    pub(crate) fn entries(&self) -> impl DoubleEndedIterator<Item = (&Symbol, &Value)> {
        iter::zip(&self.made_as.fields, &self.values)
    }

    pub(crate) fn is_alike(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.made_as, &other.made_as) || self.made_as == other.made_as
    }

    pub(crate) fn release(&mut self, owned: &mut Vec<Owned>) {
        for value in &mut self.values {
            unshare(value, owned);
        }
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        dismantle(|owned| self.release(owned));
    }
}

pub(crate) fn put_field(record: &mut Rc<Record>, field: &Value, value: &Value) -> Result<(), ErrorKind> {
    let place = record.made_as.placed(field)?;
    Rc::make_mut(record).values[place] = value.clone();
    Ok(())
}

pub(crate) fn put_fields(record: &mut Rc<Record>, tables: &[Value]) -> Result<(), ErrorKind> {
    let mut put = Vec::new();
    for table in tables {
        for (field, value) in mappings::of(table)?.entries() {
            put.push((record.made_as.placed(field)?, value.clone()));
        }
    }
    let record = Rc::make_mut(record);
    for (place, value) in put {
        record.values[place] = value;
    }
    Ok(())
}

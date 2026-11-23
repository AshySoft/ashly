use crate::builtins::Range;
use crate::error::ErrorKind;
use crate::printer::culprit;
use crate::value::Value;

pub(crate) const PLACE: usize = 3;

pub(crate) type Place = [Value; PLACE];

pub(crate) fn start(walked: Value) -> Result<Place, ErrorKind> {
    match walked {
        Value::Integer(end) => Ok(count(&Range { first: 0, last: end.saturating_sub(1), step: 1 })),
        Value::Table(table) => Ok([table.pairs(), Value::Empty, Value::Empty]),
        Value::Cons(_) | Value::Empty => Ok([walked, Value::Empty, Value::Empty]),
        _ => Err(ErrorKind::NotWalkable(culprit(&walked))),
    }
}

pub(crate) fn count(range: &Range) -> Place {
    [range.last, range.first, range.step].map(Value::Integer)
}

#[inline]
pub(crate) fn advance([rest, next, step]: &mut Place) -> Result<Option<Value>, ErrorKind> {
    match (&*rest, &*next, &*step) {
        (Value::Cons(cell), ..) => {
            let (car, cdr) = (cell.car.clone(), cell.cdr.clone());
            *rest = cdr;
            Ok(Some(car))
        }
        (&Value::Integer(last), &Value::Integer(at), &Value::Integer(step))
            if (step > 0 && at <= last) || (step < 0 && at >= last) =>
        {
            *next = at.checked_add(step).map_or(Value::Empty, Value::Integer);
            Ok(Some(Value::Integer(at)))
        }
        (Value::Empty, ..) | (_, _, Value::Integer(_)) => Ok(None),
        (tail, ..) => Err(ErrorKind::NotAList(culprit(tail))),
    }
}

pub(crate) fn zip(walked: &[Value]) -> Result<Value, ErrorKind> {
    let mut places: Vec<Place> = walked.iter().cloned().map(start).collect::<Result<_, _>>()?;
    let mut rows = Vec::new();
    loop {
        let mut row = Vec::with_capacity(places.len());
        for place in &mut places {
            let Some(value) = advance(place)? else { return Ok(Value::list(&rows)) };
            row.push(value);
        }
        rows.push(Value::list(&row));
    }
}

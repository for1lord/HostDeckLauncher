//! Prevent launching a game or server while an update is committing.
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct UpdateGate(Mutex<GateState>);
#[derive(Default)]
struct GateState {
    activities: usize,
    updating: bool,
}
pub(crate) struct Activity<'a>(&'a UpdateGate);
pub(crate) struct Update<'a>(&'a UpdateGate);

impl UpdateGate {
    pub(crate) fn activity(&self) -> Result<Activity<'_>, String> {
        let mut state = self.0.lock().map_err(|_| "Ошибка блокировки обновления")?;
        if state.updating {
            return Err("Идёт установка обновления лаунчера".into());
        }
        state.activities += 1;
        Ok(Activity(self))
    }
    pub(crate) fn update(&self) -> Result<Update<'_>, String> {
        let mut state = self.0.lock().map_err(|_| "Ошибка блокировки обновления")?;
        if state.updating || state.activities != 0 {
            return Err("Дождитесь окончания запуска игры или сервера".into());
        }
        state.updating = true;
        Ok(Update(self))
    }
}
impl Drop for Activity<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0 .0.lock() {
            s.activities -= 1;
        }
    }
}
impl Drop for Update<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0 .0.lock() {
            s.updating = false;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updates_exclude_active_and_new_launches() {
        let gate = UpdateGate::default();
        let activity = gate.activity().unwrap();
        assert!(gate.update().is_err());
        drop(activity);
        let update = gate.update().unwrap();
        assert!(gate.activity().is_err());
        assert!(gate.update().is_err());
        drop(update);
        assert!(gate.activity().is_ok());
    }
}

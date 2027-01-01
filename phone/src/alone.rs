//! Trying Crowdhum alone: a few pretend friends, each a real core of its own, on a pretend radio inside this phone.
//! What's on screen is the real thing, but nothing leaves the phone and nothing is saved.
use crate::{place::{square_at, Place}, *};
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};

const NAMES: [&str; 3] = ["Leila", "Omid", "Sara"];
/// What they call whoever is trying it.
const YOU: &str = "You";
const VIEW: &[u8] = include_bytes!("view.jpg");
/// Said by turns, as they don't understand what was written.
const ANSWERS: [&str; 4] = ["Got it! We're pretend friends, so that's about all we can say.", "Sounds good!", "OK, see you soon.", "Nice. Try sending a photo, or hold the microphone to talk."];

#[derive(Default)]
struct Eyes(Mutex<Snapshot>);
impl Watcher for Eyes {
    fn changed(&self, s: Snapshot) { *self.0.lock().unwrap() = s; }
    fn buzz(&self, _: Buzz, _: Option<String>) {}
    fn message(&self, _: String, _: String, _: Option<String>) {}
    fn sought(&self, _: String) {}
    fn stays(&self, _: String) {}
    fn lost(&self, _: String) {}
    fn note(&self, _: String) {}
}
struct Friend { p: Arc<Phone>, e: Arc<Eyes>, walking: Option<Instant> }
impl Friend { fn see(&self) -> Snapshot { self.e.0.lock().unwrap().clone() } }

#[derive(uniffi::Object)]
pub struct Trial { phone: Arc<Phone>, at: Arc<Mutex<Option<Place>>>, over: Arc<AtomicBool> }
#[uniffi::export]
impl Trial {
    /// Never while a real crowd is open.
    #[uniffi::constructor]
    pub fn start(watcher: Arc<dyn Watcher>) -> Result<Arc<Self>, Oops> {
        let (air, code) = (bt::pretend::Room::default(), new_crowd_code());
        let open = |w: Arc<dyn Watcher>| Phone::launch(Some(code.clone()), 2, w, None, Fit { home: true, ..air.clone().into() }, None);
        let phone = open(watcher)?;
        phone.name_crowd("Demo".into())?;
        let mut friends = vec![];
        // The last one is a stranger, for the public chat.
        for _ in 0..=NAMES.len() { let e = Arc::new(Eyes::default()); friends.push(Friend { p: open(e.clone())?, e, walking: None }); }
        let (at, over) = (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)));
        let (me, place, end) = (phone.clone(), at.clone(), over.clone());
        std::thread::Builder::new().name("friends".into()).spawn(move || { let _ = Play::new(me, friends, air, place, end).run(); }).map_err(|e| Oops::Say { text: e.to_string() })?;
        Ok(Arc::new(Trial { phone, at, over }))
    }
    pub fn phone(&self) -> Arc<Phone> { self.phone.clone() }
    /// Where this phone is, for warnings and pins nearby. Only the first one counts, and it stays on the phone.
    pub fn around(&self, place: Place) { self.at.lock().unwrap().get_or_insert(place); }
    /// Forget all of it. Once this returns, the watcher isn't called again.
    pub fn end(&self) { self.over.store(true, Ordering::Relaxed); self.phone.wipe(); }
}
impl Drop for Trial { fn drop(&mut self) { self.end(); } }

/// Something a friend does a little later, as people do. May fail, and then it just doesn't happen.
type Act = Box<dyn FnOnce(&[Friend]) -> Result<(), Oops> + Send>;
struct Play { me: Arc<Phone>, all: Vec<Friend>, air: bt::pretend::Room, at: Arc<Mutex<Option<Place>>>, over: Arc<AtomicBool>, soon: Vec<(Instant, Act)>, done: HashSet<String>, turn: usize }
impl Play {
    fn new(me: Arc<Phone>, all: Vec<Friend>, air: bt::pretend::Room, at: Arc<Mutex<Option<Place>>>, over: Arc<AtomicBool>) -> Self { Play { me, all, air, at, over, soon: vec![], done: HashSet::new(), turn: 0 } }
    fn after(&mut self, secs: f32, f: impl FnOnce(&[Friend]) -> Result<(), Oops> + Send + 'static) { self.soon.push((Instant::now() + Duration::from_secs_f32(secs), Box::new(f))); }
    /// Once for each of these.
    fn first(&mut self, what: &str, id: &str) -> bool { self.done.insert(format!("{what} {id}")) }
    /// None once it's over.
    fn wait(&self, f: impl Fn(&Self) -> bool) -> Option<()> {
        while !f(self) { if self.over.load(Ordering::Relaxed) { return None; } std::thread::sleep(Duration::from_millis(50)); }
        Some(())
    }
    fn run(mut self) -> Option<()> {
        self.air.strength(-72);
        self.wait(|s| s.all.iter().all(|f| !f.see().my_code.is_empty() && f.see().near as usize >= s.all.len()))?;
        let mine = self.me.run(|a| { letters(&a.node().key()) })?;
        for i in 0..NAMES.len() {
            self.me.meet(self.all[i].see().my_code, NAMES[i].into()).ok()?;
            self.all[i].p.meet(mine.clone(), YOU.into()).ok()?;
            for (j, name) in NAMES.iter().enumerate() { if i != j { self.all[i].p.meet(self.all[j].see().my_code, (*name).into()).ok()?; } }
        }
        self.wait(|s| s.all[..NAMES.len()].iter().all(|f| f.see().contacts.len() == NAMES.len() && f.see().contacts.iter().all(|c| c.reachable)))?;
        self.begin();
        let mut placed = false;
        while !self.over.load(Ordering::Relaxed) {
            let at = *self.at.lock().unwrap();
            if let (Some(p), false) = (at, placed) { placed = true; self.nearby(p); }
            self.notice();
            self.walk(at);
            let now = Instant::now();
            let (due, later) = std::mem::take(&mut self.soon).into_iter().partition(|(t, _)| *t <= now);
            self.soon = later;
            for (_, f) in Vec::<(Instant, Act)>::from(due) { let _ = f(&self.all); }
            std::thread::sleep(Duration::from_millis(200));
        }
        Some(())
    }
    fn begin(&mut self) {
        self.after(0.5, |f| f[0].p.chat("Hi! We made it. Where are you?".into(), None, None).map(drop));
        self.after(3.0, |f| f[1].p.chat("By the big screen. Write something, and we'll answer.".into(), None, None).map(drop));
        self.after(5.0, |f| f[3].p.post("Does anyone know when the music starts?".into(), None));
        self.after(6.0, |f| f[2].p.send_photo(VIEW.to_vec(), None, None).map(drop));
        self.after(8.0, |f| {
            let t = now();
            let codes = f[2].see().contacts.into_iter().map(|c| c.code).collect();
            f[2].p.plan(NewPlan { what: "Dinner together".into(), area: "food stalls".into(), spot: "the blue tent, left of the gate".into(), starts: t + 2 * 60 * MIN, opens: t + 2 * MIN, holders: codes, me_too: true })
        });
        self.after(12.0, |f| back(&f[0], |p| &p.what, "Dinner together"));
    }
    /// For which the map is needed.
    fn nearby(&mut self, p: Place) {
        let to = move |east, north| square_at(p.lat, p.lon, east, north).ok_or_else(|| Oops::Say { text: String::new() });
        self.after(1.0, move |f| f[2].p.pin("Best view of the sunset".into(), to(-2, 2)?, Some(VIEW.to_vec()), false).map(drop));
        // One that's confirmed, and one that waits for whoever is trying it.
        self.after(2.0, move |f| f[0].p.warn(Danger::Blocked, to(3, 1)?, "gate 2 is closed, use gate 3".into(), false));
        self.after(5.0, |f| { for a in f[2].see().alerts { if a.danger == Some(Danger::Blocked) && !a.backed { f[2].p.back(a.id)?; } } Ok(()) });
        self.after(9.0, move |f| f[1].p.warn(Danger::Crush, to(1, -2)?, "too many people at the front".into(), false));
    }
    /// Answers to what whoever is trying it does.
    fn notice(&mut self) {
        for i in 0..NAMES.len() {
            let s = self.all[i].see();
            for l in s.chat.iter().filter(|l| !l.mine && l.from == YOU) {
                // A photo comes in pieces.
                if l.photo.as_ref().is_some_and(|p| p.have < p.of) || !self.first("chat", &l.id) { continue; }
                let text = match &l.photo {
                    Some(p) if p.talk > 0 => "I can hear you, loud and clear!",
                    Some(p) if p.video => "Great video!",
                    Some(_) => "Great photo!",
                    None if l.meet => "On my way to you!",
                    None if l.place.is_some() => "Thanks, I know where you parked now.",
                    None => { self.turn += 1; ANSWERS[(self.turn - 1) % ANSWERS.len()] }
                };
                // Between two people, only the other one answers.
                let (who, to) = if l.only.is_some() { (i, s.contacts.iter().find(|c| c.name == YOU).map(|c| c.code.clone())) } else { (self.turn % NAMES.len(), None) };
                let (id, re) = (l.id.clone(), l.id.clone());
                self.after(1.2, move |f| f[who].p.react(id, Some(FACES[0].into())));
                self.after(2.5, move |f| f[who].p.chat(text.into(), to, Some(re)).map(drop));
            }
            for a in s.alerts.iter().filter(|a| !a.backed && !NAMES.contains(&a.from.as_str())) {
                // Two of them, as one sent to everyone doesn't count as coming from someone they know.
                if i > 1 || !self.first(&format!("alert {i}"), &a.id) { continue; }
                let (id, help) = (a.id.clone(), i == 0 && a.danger == Some(Danger::Help));
                self.after(4.0 + 2.0 * i as f32, move |f| { f[i].p.back(id)?; if help { f[i].p.chat("I saw that you need help. I'm coming!".into(), None, None)?; } Ok(()) });
            }
            for p in s.plans.iter().filter(|p| p.from == YOU && !p.backed) {
                if self.first(&format!("plan {i}"), &p.id) { let id = p.id.clone(); self.after(3.0 + 2.0 * i as f32, move |f| f[i].p.back(id)); }
            }
            for p in s.pins.iter().filter(|p| !p.mine && !NAMES.contains(&p.from.as_str())) {
                if self.first("pin", &p.id) { let id = p.id.clone(); self.after(4.0, move |f| f[i].p.comment(id, "Good to know, thanks!".into()).map(drop)); }
            }
            for w in s.sought.iter().filter(|w| !w.agreed) {
                if self.first("sought", &format!("{i} {}", now() / 10)) { let c = w.code.clone(); self.after(2.0, move |f| f[i].p.let_find(c, true)); }
            }
            for w in s.staying.iter().filter(|w| !w.agreed && !w.mine) {
                if self.first("stay", &format!("{i} {}", now() / 10)) { let c = w.code.clone(); self.after(2.0, move |f| f[i].p.let_stay(c, true)); }
            }
        }
        let s = self.all[NAMES.len()].see();
        for l in s.posts.iter().filter(|l| !l.mine) {
            if self.first("post", &l.id) { let id = l.id.clone(); self.after(2.0, move |f| f[NAMES.len()].p.post("Thanks for writing! I'm a pretend stranger.".into(), Some(id))); }
        }
    }
    /// Whoever is being looked for comes closer, so there's something to see without walking.
    fn walk(&mut self, at: Option<Place>) {
        let mut near = None;
        for i in 0..NAMES.len() {
            if !self.all[i].see().sought.iter().any(|w| w.agreed) { self.all[i].walking = None; continue; }
            let t = self.all[i].walking.get_or_insert_with(Instant::now).elapsed().as_secs();
            near = Some(t);
            // North of here, 100 meters at first, a brisk walk.
            if let Some(p) = at { if self.first("step", &format!("{i} {}", now() / 2)) { let _ = self.all[i].p.here(Place { lat: p.lat + 100u64.saturating_sub(4 * t).max(4) as f64 / 111_320.0, lon: p.lon }, 8.0); } }
        }
        self.air.strength(near.map_or(-72, |t| (-92 + 2 * t.min(22) as i16).min(-48)));
    }
}
fn back(f: &Friend, name: impl Fn(&Plan) -> &String, what: &str) -> Result<(), Oops> { match f.see().plans.iter().find(|p| name(p) == what) { Some(p) => f.p.back(p.id.clone()), None => Ok(()) } }

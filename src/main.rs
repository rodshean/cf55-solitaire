use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use rand::{seq::SliceRandom, thread_rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use std::{sync::Arc};
use tokio::sync::Mutex;
use tower_http::services::ServeDir;
// CORS, exactly as Salt & Pepper does it — see the comment at the router.
use tower_http::cors::CorsLayer;
use axum::http::{header, Method};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Suit { Hearts, Diamonds, Clubs, Spades }

impl Suit {
    const ALL: [Suit; 4] = [Suit::Hearts, Suit::Diamonds, Suit::Clubs, Suit::Spades];
    fn is_red(self) -> bool { matches!(self, Suit::Hearts | Suit::Diamonds) }
    fn symbol(self) -> &'static str {
        match self {
            Suit::Hearts => "♥",
            Suit::Diamonds => "♦",
            Suit::Clubs => "♣",
            Suit::Spades => "♠",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Card { id: u8, suit: Suit, rank: u8, face_up: bool }

impl Card {
    fn rank_label(self) -> String {
        match self.rank {
            1 => "A".into(), 11 => "J".into(), 12 => "Q".into(), 13 => "K".into(),
            n => n.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "pile", content = "index", rename_all = "lowercase")]
enum PileRef { Stock, Waste, Foundation(usize), Tableau(usize) }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct BoardState {
    stock: Vec<Card>, waste: Vec<Card>, foundations: [Vec<Card>; 4],
    tableau: [Vec<Card>; 7], draw_count: usize, moves: u32, won: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct HintMove { from: PileRef, card_index: usize, to: PileRef, description: String }

#[derive(Clone, Debug, Serialize, Deserialize)]
struct GameState { board: BoardState, history: Vec<BoardState>, message: String, hint: Option<HintMove> }

#[derive(Deserialize)]
struct NewGameReq { draw_count: Option<usize>, seed: Option<u64> }

#[derive(Deserialize)]
struct MoveReq { from: PileRef, card_index: usize, to: PileRef }

impl BoardState {
    fn new_deal(draw_count: usize, seed: Option<u64>) -> Self {
        let count = if draw_count == 3 { 3 } else { 1 };
        let mut deck = Vec::with_capacity(52);
        let mut id: u8 = 1;
        for suit in Suit::ALL {
            for rank in 1..=13 {
                deck.push(Card { id, suit, rank, face_up: false });
                id += 1;
            }
        }
        match seed {
            Some(s) => deck.shuffle(&mut ChaCha8Rng::seed_from_u64(s)),
            None => deck.shuffle(&mut thread_rng()),
        }
        let mut tableau: [Vec<Card>; 7] = Default::default();
        for col in 0..7 {
            for row in 0..=col {
                let mut card = deck.pop().unwrap();
                card.face_up = row == col;
                tableau[col].push(card);
            }
        }
        Self { stock: deck, waste: Vec::new(), foundations: Default::default(), tableau, draw_count: count, moves: 0, won: false }
    }

    fn flip_tableau_tops(&mut self) {
        for col in &mut self.tableau {
            if let Some(last) = col.last_mut() { last.face_up = true; }
        }
    }

    fn check_win(&mut self) { self.won = self.foundations.iter().all(|f| f.len() == 13); }

    fn draw_from_stock(&mut self) -> bool {
        if !self.stock.is_empty() {
            let n = self.draw_count.min(self.stock.len());
            for _ in 0..n {
                if let Some(mut card) = self.stock.pop() { card.face_up = true; self.waste.push(card); }
            }
            self.moves += 1;
            true
        } else if !self.waste.is_empty() {
            let mut recycled = std::mem::take(&mut self.waste);
            recycled.reverse();
            for card in &mut recycled { card.face_up = false; }
            self.stock = recycled;
            self.moves += 1;
            true
        } else { false }
    }

    fn can_move(&self, from: &PileRef, card_index: usize, to: &PileRef) -> bool {
        let moving_cards: Vec<Card> = match from {
            PileRef::Waste => {
                if card_index + 1 != self.waste.len() { return false; }
                vec![self.waste[card_index]]
            }
            PileRef::Foundation(f) => {
                if *f >= 4 || card_index + 1 != self.foundations[*f].len() { return false; }
                vec![self.foundations[*f][card_index]]
            }
            PileRef::Tableau(t) => {
                if *t >= 7 || card_index >= self.tableau[*t].len() { return false; }
                let slice = &self.tableau[*t][card_index..];
                if slice.is_empty() || slice.iter().any(|c| !c.face_up) { return false; }
                slice.to_vec()
            }
            PileRef::Stock => return false,
        };
        let Some(lead) = moving_cards.first().copied() else { return false; };
        match to {
            PileRef::Foundation(f) => {
                if *f >= 4 || moving_cards.len() != 1 { return false; }
                match self.foundations[*f].last() {
                    None => lead.rank == 1,
                    Some(top) => top.suit == lead.suit && lead.rank == top.rank + 1,
                }
            }
            PileRef::Tableau(t) => {
                if *t >= 7 || matches!(from, PileRef::Tableau(src) if src == t) { return false; }
                match self.tableau[*t].last() {
                    None => lead.rank == 13,
                    Some(top) => top.face_up && top.suit.is_red() != lead.suit.is_red() && lead.rank + 1 == top.rank,
                }
            }
            _ => false,
        }
    }

    fn apply_move(&mut self, from: &PileRef, card_index: usize, to: &PileRef) -> bool {
        if !self.can_move(from, card_index, to) { return false; }
        let moved: Vec<Card> = match from {
            PileRef::Waste => vec![self.waste.pop().unwrap()],
            PileRef::Foundation(f) => vec![self.foundations[*f].pop().unwrap()],
            PileRef::Tableau(t) => self.tableau[*t].split_off(card_index),
            PileRef::Stock => return false,
        };
        match to {
            PileRef::Foundation(f) => self.foundations[*f].extend(moved),
            PileRef::Tableau(t) => self.tableau[*t].extend(moved),
            _ => return false,
        }
        self.flip_tableau_tops();
        self.moves += 1;
        self.check_win();
        true
    }

    fn find_hint(&self) -> Option<HintMove> {
        if !self.waste.is_empty() {
            let idx = self.waste.len() - 1;
            let c = self.waste[idx];
            for f in 0..4 {
                if self.can_move(&PileRef::Waste, idx, &PileRef::Foundation(f)) {
                    return Some(HintMove { from: PileRef::Waste, card_index: idx, to: PileRef::Foundation(f), description: format!("Move {}{} to Foundation", c.rank_label(), c.suit.symbol()) });
                }
            }
        }
        for col in 0..7 {
            if !self.tableau[col].is_empty() {
                let idx = self.tableau[col].len() - 1;
                let c = self.tableau[col][idx];
                for f in 0..4 {
                    if self.can_move(&PileRef::Tableau(col), idx, &PileRef::Foundation(f)) {
                        return Some(HintMove { from: PileRef::Tableau(col), card_index: idx, to: PileRef::Foundation(f), description: format!("Move {}{} to Foundation", c.rank_label(), c.suit.symbol()) });
                    }
                }
            }
        }
        for col in 0..7 {
            for idx in 0..self.tableau[col].len() {
                let c = self.tableau[col][idx];
                if !c.face_up || (idx == 0 && c.rank == 13) { continue; }
                for dst in 0..7 {
                    if dst != col && self.can_move(&PileRef::Tableau(col), idx, &PileRef::Tableau(dst)) {
                        return Some(HintMove { from: PileRef::Tableau(col), card_index: idx, to: PileRef::Tableau(dst), description: format!("Move {}{} to Column {}", c.rank_label(), c.suit.symbol(), dst + 1) });
                    }
                }
            }
        }
        if !self.waste.is_empty() {
            let idx = self.waste.len() - 1;
            let c = self.waste[idx];
            for dst in 0..7 {
                if self.can_move(&PileRef::Waste, idx, &PileRef::Tableau(dst)) {
                    return Some(HintMove { from: PileRef::Waste, card_index: idx, to: PileRef::Tableau(dst), description: format!("Move {}{} to Column {}", c.rank_label(), c.suit.symbol(), dst + 1) });
                }
            }
        }
        if !self.stock.is_empty() || !self.waste.is_empty() {
            return Some(HintMove {
                from: PileRef::Stock, card_index: 0, to: PileRef::Waste,
                description: if self.stock.is_empty() { "Tap Stock to recycle waste".into() } else { "Tap Stock to draw cards".into() },
            });
        }
        None
    }
}

type SharedState = Arc<Mutex<GameState>>;

async fn get_state(State(s): State<SharedState>) -> Json<GameState> { Json(s.lock().await.clone()) }

async fn new_game(State(s): State<SharedState>, Json(p): Json<NewGameReq>) -> Json<GameState> {
    let mut g = s.lock().await;
    let board = BoardState::new_deal(p.draw_count.unwrap_or(g.board.draw_count), p.seed);
    let hint = board.find_hint();
    *g = GameState { board, history: Vec::new(), message: "New Klondike deal ready — tap a card, then tap a destination.".into(), hint };
    Json(g.clone())
}

async fn draw_card(State(s): State<SharedState>) -> Json<GameState> {
    let mut g = s.lock().await;
    let snap = g.board.clone();
    if g.board.draw_from_stock() {
        g.history.push(snap);
        g.message = format!("Drew card(s) — {} move(s).", g.board.moves);
    } else {
        g.message = "No cards left in Stock or Waste.".into();
    }
    g.hint = g.board.find_hint();
    Json(g.clone())
}

async fn make_move(State(s): State<SharedState>, Json(r): Json<MoveReq>) -> Result<Json<GameState>, (StatusCode, Json<GameState>)> {
    let mut g = s.lock().await;
    let snap = g.board.clone();
    if g.board.apply_move(&r.from, r.card_index, &r.to) {
        g.history.push(snap);
        g.message = if g.board.won { format!("Cleared all four foundations in {} moves!", g.board.moves) } else { format!("Move completed ({} moves).", g.board.moves) };
        g.hint = g.board.find_hint();
        Ok(Json(g.clone()))
    } else {
        g.message = "That move isn't legal under Klondike rules.".into();
        g.hint = g.board.find_hint();
        Err((StatusCode::BAD_REQUEST, Json(g.clone())))
    }
}

async fn undo_move(State(s): State<SharedState>) -> Json<GameState> {
    let mut g = s.lock().await;
    if let Some(prev) = g.history.pop() { g.board = prev; g.message = "Undid last move.".into(); }
    else { g.message = "Nothing left to undo.".into(); }
    g.hint = g.board.find_hint();
    Json(g.clone())
}

async fn hint_move(State(s): State<SharedState>) -> Json<GameState> {
    let mut g = s.lock().await;
    let hint = g.board.find_hint();
    g.hint = hint.clone();
    g.message = hint.map(|h| format!("Hint: {}", h.description)).unwrap_or_else(|| "No legal moves left — try Undo or New Deal.".into());
    Json(g.clone())
}

#[tokio::main]
async fn main() {
    let board = BoardState::new_deal(1, None);
    let hint = board.find_hint();
    let state: SharedState = Arc::new(Mutex::new(GameState {
        board, history: Vec::new(), message: "Coffee Friends 55 Solitaire ready — tap a card to begin.".into(), hint,
    }));
    // CORS: allow any origin.
    //
    // ⚠️ DELIBERATELY `Any`, copied from Salt & Pepper, which learned it the hard
    // way on 2026-12-12: a tight allow-list meant any origin not on it got NO
    // header, the page's fetch failed SILENTLY, and the board rendered empty with
    // nothing in the console. That cost an hour spent blaming the game code.
    //
    // Nothing here is secret — it returns card positions for a game the caller is
    // already playing. Restricting origin protects nothing and turns every future
    // deployment into a silent failure.
    let cors = CorsLayer::new()
        .allow_origin(axum::http::header::HeaderValue::from_static("*"))
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE]);

    let app = Router::new()
        .route("/api/state", get(get_state))
        .route("/api/new", post(new_game))
        .route("/api/draw", post(draw_card))
        .route("/api/move", post(make_move))
        .route("/api/undo", post(undo_move))
        .route("/api/hint", post(hint_move))
        .route("/health", get(|| async { "ok" }))
        // ⚠️ `static`, NOT an absolute path.
        // This used to read "/Users/rodshean/Sites/cf55-solitaire-rs/static" — this
        // Mac's path. In a container there is no /Users/rodshean, so the image
        // would start fine and serve NOTHING, with no error. Relative to the
        // working directory, which the Dockerfile sets to /app.
        .fallback_service(ServeDir::new("static"))
        .layer(cors)
        .with_state(state);

    // Bind address from the environment, exactly like Salt & Pepper.
    // On the Mac the default is loopback; in the container the Dockerfile sets
    // 0.0.0.0 so the host and proxy can reach it.
    let addr = std::env::var("SOLITAIRE_ADDR").unwrap_or_else(|_| "127.0.0.1:8097".to_string());
    println!("\n  Coffee Friends 55 Solitaire  http://{addr}/\n");
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap_or_else(|e| panic!("could not bind {addr}: {e}"));
    axum::serve(listener, app).await.unwrap();
}

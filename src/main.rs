// Xilem GUI for the tiny Salewski chess engine
// v0.6 -- 07-NOV-2026
// (C) 2015 - 2032 Dr. Stefan Salweski

use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

//use masonry::properties::types::AsUnit;
use masonry::layout::AsUnit;
//use masonry::properties::types::Length;
use masonry::layout::Length;
//#[cfg(not(feature = "useSystemFont"))]
use masonry::dpi::LogicalSize;
use masonry_winit::app::{EventLoop, EventLoopBuilder};
use tokio::time;
use winit::error::EventLoopError;
#[cfg(not(feature = "useSystemFont"))]
use xilem::Blob;
use xilem::view::CrossAxisAlignment;
use xilem::{
    Color, WidgetView, WindowOptions, Xilem,
    core::fork,
    view::{
        FlexExt, FlexSpacer, GridExt, GridTrackSize, button, checkbox, flex_col, flex_row, grid,
        label, prose, repeat_tracks, sized_box, slider, task, text_button,
    },
};
//use xilem_core::Edit;
use masonry::parley::style::LineHeight::FontSizeRelative;
use xilem::style::Style;

mod engine;

const TIMER_TICK_MS: u64 = 100;
const TIMER_TICK_SECS: f64 = TIMER_TICK_MS as f64 / 1000.0;
const BOARD_SIZE: usize = 8;
const GAP: Length = Length::const_px(12.0);
const TINY_GAP: Length = Length::const_px(4.0);

#[derive(Clone, Copy, Debug)]
enum Piece {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    White,
    Black,
}

#[derive(Clone, Copy, Debug)]
struct ColoredPiece {
    piece: Piece,
    side: Side,
}

type BoardView = [[Option<ColoredPiece>; BOARD_SIZE]; BOARD_SIZE];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayerKind {
    Human,
    Engine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Waiting to decide whose turn it is next.
    Uninitialized,
    /// Game is over; input is effectively disabled.
    Inactive,
    /// Human can select a piece to move.
    Ready,
    /// Human clicked a destination square; apply the move.
    MoveAttempt,
    /// Engine is thinking in the background.
    EngineThinking,
    /// Engine move has been produced; apply it.
    EnginePlaying,
}

/// Map a "engine plays this side" boolean to a PlayerKind.
const PLAYER_FOR_ENGINE_FLAG: [PlayerKind; 2] = [PlayerKind::Human, PlayerKind::Engine];

fn engine_to_board(engine_board: engine::Board) -> BoardView {
    use Piece::*;
    use Side::{Black, White};

    let mut board = [[None; BOARD_SIZE]; BOARD_SIZE];

    for (i, &val) in engine_board.iter().enumerate() {
        let piece_side = match val {
            1 => Some((Pawn, White)),
            2 => Some((Knight, White)),
            3 => Some((Bishop, White)),
            4 => Some((Rook, White)),
            5 => Some((Queen, White)),
            6 => Some((King, White)),
            -1 => Some((Pawn, Black)),
            -2 => Some((Knight, Black)),
            -3 => Some((Bishop, Black)),
            -4 => Some((Rook, Black)),
            -5 => Some((Queen, Black)),
            -6 => Some((King, Black)),
            _ => None,
        };
        if let Some((piece, side)) = piece_side {
            board[i / BOARD_SIZE][i % BOARD_SIZE] = Some(ColoredPiece { piece, side });
        }
    }
    board
}

fn piece_unicode(piece: ColoredPiece, solid: bool) -> &'static str {
    use Piece::*;
    use Side::{Black, White};

    // When `solid` is true, always draw the black glyph.
    let effective_side = if solid { Black } else { piece.side };

    match (piece.piece, effective_side) {
        (King, White) => "♔",
        (Queen, White) => "♕",
        (Rook, White) => "♖",
        (Bishop, White) => "♗",
        (Knight, White) => "♘",
        (Pawn, White) => "♙",
        (King, Black) => "♚",
        (Queen, Black) => "♛",
        (Rook, Black) => "♜",
        (Bishop, Black) => "♝",
        (Knight, Black) => "♞",
        (Pawn, Black) => "♟",
    }
}

struct AppState {
    /// Current engine game state.
    game: Arc<Mutex<engine::Game>>,
    /// Receiver for the background engine thread replying with a move.
    rx: Option<mpsc::Receiver<engine::Move>>,
    /// View of the board as Unicode pieces; derived from `game`.
    board: BoardView,
    /// Currently selected square (for human moves).
    selected: Option<(usize, usize)>,
    /// Per-square tags for highlighting last move, possible moves, etc.
    square_tags: engine::Board,
    /// High-level application phase (whose turn, what we're waiting for).
    phase: Phase,
    /// Status line below controls.
    status: String,
    /// Player on each side (0 = white, 1 = black).
    players: [PlayerKind; 2],
    /// UI flags for checkboxes.
    engine_plays_white: bool,
    engine_plays_black: bool,
    /// If true, use "solid" Unicode pieces (always black glyphs).
    use_solid_unicode: bool,
    /// If true, draw board from white's perspective; otherwise black's.
    rotated: bool,
    /// If false, the periodic task isn't scheduled.
    active: bool,
    /// Time per engine move (seconds).
    time_per_move: f64,
    /// Accumulated clock time in seconds for [white, black].
    time_elapsed: [f64; 2],
    /// Current side to move (0 = white, 1 = black).
    turn: usize,
    /// Pending human move as linear indices (from, to), if any.
    pending_move: Option<(usize, usize)>,
    /// Move list in text form.
    movelist: Vec<String>,
}

impl Default for AppState {
    fn default() -> Self {
        let game = engine::new_game();
        let board = engine_to_board(engine::get_board(&game));

        Self {
            game: Arc::new(Mutex::new(game)),
            rx: None,
            board,
            selected: None,
            square_tags: [0; 64],
            phase: Phase::Uninitialized,
            status: "Tiny chess".into(),
            players: [PlayerKind::Human, PlayerKind::Engine],
            engine_plays_white: false,
            engine_plays_black: true,
            use_solid_unicode: false,
            rotated: false,
            active: true,
            time_per_move: 1.5,
            time_elapsed: [0.0, 0.0],
            turn: 0,
            pending_move: None,
            movelist: Vec::new(),
        }
    }
}

impl AppState {
    fn new_game(&mut self) {
        let game = engine::new_game();
        self.board = engine_to_board(engine::get_board(&game));
        self.game = Arc::new(Mutex::new(game));
        self.rx = None;
        self.square_tags = [0; 64];
        self.selected = None;
        self.pending_move = None;
        self.phase = Phase::Uninitialized;
        self.status = "Tiny chess".into();
        self.time_elapsed = [0.0, 0.0];
        self.turn = 0;
        self.movelist.clear();
    }

    fn player_settings_changed(&mut self) {
        if matches!(self.phase, Phase::Ready | Phase::MoveAttempt) {
            self.selected = None;
            self.pending_move = None;
            self.square_tags = [0; 64];
            self.phase = Phase::Uninitialized;
        }
    }

    fn formatted_clock(secs: f64) -> String {
        // Simple "MM:SS" display
        let total = secs.round() as u64;
        let minutes = total / 60;
        let seconds = total % 60;
        format!("{minutes:02}:{seconds:02}")
    }

    fn movelist_text(&self) -> String {
        self.movelist
            .chunks(2)
            .enumerate()
            .map(|(idx, chunk)| match chunk {
                [a, b] => format!("{:>3}. {:>7}  {}", idx + 1, a, b),
                [a] => format!("{:>3}. {:>7}", idx + 1, a),
                _ => unreachable!(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Called periodically by the Xilem `task` to advance the game / UI state.
    fn tick(&mut self) {
        // Only advance clocks during active phases.
        if matches!(
            self.phase,
            Phase::Ready | Phase::MoveAttempt | Phase::EngineThinking | Phase::EnginePlaying
        ) {
            self.time_elapsed[self.turn] += TIMER_TICK_SECS;
        }

        // Periodically sync our board view from the engine state.
        if let Ok(game) = self.game.try_lock() {
            self.board = engine_to_board(engine::get_board(&game));
        }

        match self.phase {
            Phase::Uninitialized => {
                if let Ok(game) = self.game.lock() {
                    let turn = game.move_counter as usize % 2;
                    self.turn = turn;
                    let player = self.players[turn];
                    self.phase = match player {
                        PlayerKind::Human => Phase::Ready,
                        PlayerKind::Engine => Phase::EngineThinking,
                    };
                }
            }
            Phase::MoveAttempt => {
                if let Some((from_idx, to_idx)) = self.pending_move.take() {
                    let from = from_idx as i8;
                    let to = to_idx as i8;

                    let mut game = self.game.lock().unwrap();

                    let valid = engine::move_is_valid2(&mut game, from as i64, to as i64);

                    self.square_tags = [0; 64];

                    if from_idx == to_idx || !valid {
                        self.status = "Invalid move.".into();
                    } else {
                        let flag = engine::do_move(&mut game, from, to, false);
                        let notation = engine::move_to_str(&game, from, to, flag);
                        self.movelist.push(notation.clone());
                        self.status = notation;
                        self.square_tags[from_idx] = 2;
                        self.square_tags[to_idx] = 2;
                    }
                }
                self.phase = Phase::Uninitialized;
            }
            Phase::EngineThinking => {
                // Switch to "playing" and start a background thread to compute a move.
                self.phase = Phase::EnginePlaying;

                if let Ok(mut game) = self.game.try_lock() {
                    game.secs_per_move = self.time_per_move as f32;
                }

                let (tx, rx) = mpsc::channel();
                self.rx = Some(rx);
                let game_clone = Arc::clone(&self.game);

                thread::spawn(move || {
                    let chess_move = engine::reply(&mut game_clone.lock().unwrap());
                    let _ = tx.send(chess_move);
                });
            }
            Phase::EnginePlaying => {
                if let Some(rx) = &self.rx {
                    if let Ok(mv) = rx.try_recv() {
                        //println!("hhhhhhhhhhhhhhhhhhh{}", mv.checkmate_in);
                        let mut game = self.game.lock().unwrap();
                        self.rx = None;
                        if mv.state == engine::STATE_STALEMATE {
                            self.status = "Stalemate, game terminated!".into();
                            self.phase = Phase::Inactive;
                            return;
                        }
                        let stop =
                            mv.score < -engine::KING_VALUE_DIV_2 as i64 && mv.checkmate_in == 0;
                        if !stop {
                            self.square_tags = [0; 64];
                            self.square_tags[mv.src as usize] = 2;
                            self.square_tags[mv.dst as usize] = 2;
                            let flag =
                                engine::do_move(&mut game, mv.src as i8, mv.dst as i8, false);
                            let notation =
                                engine::move_to_str(&game, mv.src as i8, mv.dst as i8, flag);
                            self.movelist.push(notation.clone());
                            if mv.score.abs() > engine::KING_VALUE_DIV_2 as i64 {
                                self.status = notation.clone();
                            } else {
                                self.status = format!("{notation} (scr: {})", mv.score);
                            }
                        }
                        self.phase = Phase::Uninitialized;
                        if mv.score.abs() > engine::KING_VALUE_DIV_2 as i64 {
                            if mv.checkmate_in == 0 {
                                self.status = "Checkmate, game terminated!".into();
                                self.phase = Phase::Inactive;
                            } else {
                                self.status
                                    .push_str(&format!(" Checkmate in {}", mv.checkmate_in));
                            }
                        }
                    }
                }
            }
            // Ready / Inactive and any other phases: nothing special on tick.
            _ => {}
        }
    }
}

fn board_grid(state: &mut AppState) -> impl WidgetView<AppState> + use<> {
    let mut cells = Vec::with_capacity(BOARD_SIZE * BOARD_SIZE);

    for row in 0..BOARD_SIZE {
        for col in 0..BOARD_SIZE {
            let idx = row * BOARD_SIZE + col;

            let (draw_row, draw_col) = if state.rotated {
                (row, col)
            } else {
                (BOARD_SIZE - 1 - row, BOARD_SIZE - 1 - col)
            };

            let shade = match state.square_tags[idx] {
                2 => 25,
                1 => 50,
                _ => 0,
            };

            let color = if (row + col) % 2 == 0 {
                Color::from_rgb8(255, 255, 255 - shade)
            } else {
                Color::from_rgb8(205, 205, 205 - shade)
            };

            let label_text = state.board[row][col]
                .map(|p| piece_unicode(p, state.use_solid_unicode))
                .unwrap_or(" ");

            let base = label(label_text).text_size(96.0);
            #[cfg(not(feature = "useSystemFont"))]
            //let base = base.font(FontStyle::Source("Noto Sans Symbols 2".into()));
            let base = base.font("Noto Sans Symbols 2");
            let label_piece = base
                .line_height(FontSizeRelative(1.1)) // needed for latest Xilem
                .color(Color::BLACK);

            let cell = button(label_piece, move |s: &mut AppState| {
                if s.phase != Phase::Ready {
                    return;
                }
                let clicked = (row, col);

                match s.selected {
                    None => {
                        // First click: select a piece and show its legal moves.
                        if s.board[row][col].is_some() {
                            s.selected = Some(clicked);
                            s.pending_move = None;
                            s.square_tags = [0; 64];

                            for m in engine::tag(&mut s.game.lock().unwrap(), idx as i64) {
                                s.square_tags[m.di as usize] = 1;
                            }
                            s.square_tags[idx] = -1;
                            s.phase = Phase::Ready;
                        }
                    }
                    Some(prev) if prev != clicked => {
                        // Second click: attempt a move.
                        let from_idx = prev.0 * BOARD_SIZE + prev.1;
                        s.pending_move = Some((from_idx, idx));
                        s.selected = None;
                        s.phase = Phase::MoveAttempt;
                    }
                    Some(_) => {
                        // Second click on same square: deselect.
                        s.selected = None;
                        s.pending_move = None;
                        s.square_tags = [0; 64];
                    }
                }
            })
            //.padding(0.0)
            .padding(Length::const_px(0.0))
            .background_color(color)
            //.corner_radius(0.0)
            .corner_radius(Length::const_px(0.0))
            .grid_pos(draw_col as u16, draw_row as u16);

            cells.push(cell);
        }
    }

    grid(cells) //, BOARD_SIZE as i32, BOARD_SIZE as i32)
        .columns(repeat_tracks(BOARD_SIZE, GridTrackSize::FRACTION))
        .rows(repeat_tracks(BOARD_SIZE, GridTrackSize::FRACTION))
}

fn settings_panel(state: &mut AppState) -> impl WidgetView<AppState> + use<> {
    let movelist_text = state.movelist_text();

    flex_col((
        FlexSpacer::Fixed(GAP),
        label(&*state.status),
        FlexSpacer::Fixed(TINY_GAP),
        label(format!(
            "White: {}",
            AppState::formatted_clock(state.time_elapsed[0])
        )),
        label(format!(
            "Black: {}",
            AppState::formatted_clock(state.time_elapsed[1])
        )),
        FlexSpacer::Fixed(TINY_GAP),
        label(format!("{:.2} sec/move", state.time_per_move)),
        slider(
            0.1,
            5.0,
            state.time_per_move,
            |state: &mut AppState, val| {
                state.time_per_move = val;
            },
        ),
        checkbox(
            "Engine plays white",
            state.engine_plays_white,
            |s: &mut AppState, _| {
                s.engine_plays_white = !s.engine_plays_white;
                s.players[0] = PLAYER_FOR_ENGINE_FLAG[s.engine_plays_white as usize];
                s.player_settings_changed();
            },
        ),
        checkbox(
            "Engine plays black",
            state.engine_plays_black,
            |s: &mut AppState, _| {
                s.engine_plays_black = !s.engine_plays_black;
                s.players[1] = PLAYER_FOR_ENGINE_FLAG[s.engine_plays_black as usize];
                s.player_settings_changed();
            },
        ),
        text_button("Rotate", |s: &mut AppState| {
            s.rotated = !s.rotated;
        }),
        text_button("New game", |s: &mut AppState| {
            s.new_game();
        }),
        text_button("Print movelist", |s: &mut AppState| {
            if let Ok(game) = s.game.lock() {
                engine::print_move_list(&game);
            }
        }),
        sized_box(prose(movelist_text)).width(200_i32.px()),
        FlexSpacer::Fixed(GAP),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .gap(GAP)
}

fn main_layout(state: &mut AppState) -> impl WidgetView<AppState> + use<> {
    flex_row((
        FlexSpacer::Fixed(GAP),
        settings_panel(state),
        flex_col((
            FlexSpacer::Fixed(GAP),
            board_grid(state).flex(1.0),
            FlexSpacer::Fixed(GAP),
        ))
        .flex(1.0),
        FlexSpacer::Fixed(GAP),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .gap(GAP)
}

fn app_logic(state: &mut AppState) -> impl WidgetView<AppState> + use<> {
    fork(
        main_layout(state),
        state.active.then(|| {
            task(
                |proxy, _| async move {
                    let mut interval = time::interval(Duration::from_millis(TIMER_TICK_MS));
                    while proxy.message(()).is_ok() {
                        interval.tick().await;
                    }
                },
                |s: &mut AppState, _| {
                    s.tick();
                },
            )
        }),
    )
}

#[cfg(not(feature = "useSystemFont"))]
const NOTO_SANS_SYMBOLS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/resources/fonts/noto_sans_symbols_2/",
    "NotoSansSymbols2-Regular.ttf"
));

fn run(event_loop: EventLoopBuilder) -> Result<(), EventLoopError> {
    let app = Xilem::new_simple(
        AppState::default(),
        app_logic,
        WindowOptions::new("Xilem Chess GUI")
            .with_min_inner_size(LogicalSize::new(800.0, 800.0))
            .with_initial_inner_size(LogicalSize::new(1200.0, 1000.0)),
    );
    #[cfg(not(feature = "useSystemFont"))]
    let app = app.with_font(Blob::new(Arc::new(NOTO_SANS_SYMBOLS)));
    app.run_in(event_loop)
}

fn main() -> Result<(), EventLoopError> {
    run(EventLoop::with_user_event())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_game_detaches_busy_engine_and_resets_game_state() {
        let mut state = AppState::default();
        let old_game = Arc::clone(&state.game);
        let _busy = old_game.lock().unwrap();
        let (tx, rx) = mpsc::channel();
        state.rx = Some(rx);
        state.phase = Phase::EnginePlaying;
        state.selected = Some((1, 1));
        state.pending_move = Some((1, 2));
        state.square_tags[1] = 2;
        state.status = "Old game".into();
        state.time_elapsed = [10.0, 20.0];
        state.turn = 1;
        state.movelist.push("old move".into());
        state.rotated = true;

        state.new_game();

        assert!(!Arc::ptr_eq(&state.game, &old_game));
        assert!(tx.send(engine::Move::default()).is_err());
        assert_eq!(state.phase, Phase::Uninitialized);
        assert!(state.selected.is_none() && state.pending_move.is_none());
        assert_eq!(state.square_tags, [0; 64]);
        assert_eq!(state.status, "Tiny chess");
        assert_eq!(state.time_elapsed, [0.0, 0.0]);
        assert_eq!(state.turn, 0);
        assert!(state.movelist.is_empty());
        assert!(state.rotated);
    }

    #[test]
    fn player_changes_do_not_interrupt_search_or_reactivate_finished_game() {
        let mut state = AppState::default();
        state.phase = Phase::EnginePlaying;
        state.player_settings_changed();
        assert_eq!(state.phase, Phase::EnginePlaying);
        state.phase = Phase::Inactive;
        state.player_settings_changed();
        assert_eq!(state.phase, Phase::Inactive);
        state.phase = Phase::Ready;
        state.selected = Some((1, 1));
        state.player_settings_changed();
        assert_eq!(state.phase, Phase::Uninitialized);
        assert!(state.selected.is_none());
    }
}

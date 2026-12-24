//! The iPhone app (docs/design/iphone.md). `ios/run.sh` builds and runs it in the simulator;
//! on a Mac it takes Rune's headless flags (`--snap`).

fn main() {
    sportsline::phone::run();
}

default:
    @just --list

check:
    cargo run --locked --target-dir target/xtask -p xtask -- check

docs:
    cargo run --locked --target-dir target/xtask -p xtask -- docs

dependencies:
    cargo run --locked --target-dir target/xtask -p xtask -- dependencies

sources:
    cargo run --locked --target-dir target/xtask -p xtask -- sources fetch

assets *check:
    cargo run --locked --target-dir target/xtask -p xtask -- assets {{ check }}

traces *check:
    cargo run --locked --target-dir target/xtask -p xtask -- traces {{ check }}

peripherals:
    cargo run --locked --target-dir target/xtask -p xtask -- peripherals

screens:
    cargo run --locked --target-dir target/xtask -p xtask -- screens

[positional-arguments]
sim *args:
    cargo run --locked --target-dir target/xtask -p xtask -- sim "$@"

sim-arguments:
    cargo run --locked --target-dir target/xtask -p xtask -- sim-arguments

[positional-arguments]
knobctl *args:
    cargo run --locked -p knobctl -- "$@"

firmware variant="all":
    cargo run --locked --target-dir target/xtask -p xtask -- firmware {{ variant }}

firmware-clippy variant="all":
    cargo run --locked --target-dir target/xtask -p xtask -- firmware-clippy {{ variant }}

firmware-probe:
    cargo run --locked --target-dir target/xtask -p xtask -- firmware-probe

emulator:
    cargo run --locked --target-dir target/xtask -p xtask -- emulator

assistant-session:
    cargo run --locked --target-dir target/xtask -p xtask -- assistant-session

verification-image:
    cargo run --locked --target-dir target/xtask -p xtask -- verification-image

proofs:
    cargo run --locked --target-dir target/xtask -p xtask -- proofs

mutations:
    cargo run --locked --target-dir target/xtask -p xtask -- mutations

campaign:
    cargo run --locked --target-dir target/xtask -p xtask -- campaign

fuzz:
    cargo run --locked --target-dir target/xtask -p xtask -- fuzz

miri:
    cargo run --locked --target-dir target/xtask -p xtask -- miri

check-assurance:
    cargo run --locked --target-dir target/xtask -p xtask -- check-assurance

[positional-arguments]
fresh-check revision="HEAD":
    cargo run --locked --target-dir target/xtask -p xtask -- fresh-check "$1"

[positional-arguments]
flash port variant="radio-a":
    cargo run --locked --target-dir target/xtask -p xtask -- flash "$1" "$2"

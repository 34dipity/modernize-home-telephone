set shell := ["sh", "-eu", "-c"]

default:
    @just --list

check:
    mise x -- cargo xtask check

api:
    mise x -- cargo xtask api --update

security:
    mise x -- cargo xtask security

lab:
    mise x -- cargo xtask lab

package-inputs:
    mise x -- cargo test --locked -p xtask --features upstream-archives --test cached_packages

verification example:
    mise x -- cargo run --locked -p xtask --features upstream-archives --example {{ quote(example) }}

lab-call number="0312345678" patience="30" talk="20":
    mise x -- cargo xtask lab-call --number {{ quote(number) }} --patience {{ quote(patience) }} --talk {{ quote(talk) }}

browser:
    mise x -- cargo xtask browser

deployment:
    mise x -- cargo xtask rehearse

proof:
    mise x -- cargo xtask verify proof

miri:
    mise x -- cargo xtask verify miri

fuzz:
    mise x -- cargo xtask verify fuzz

mutants: && plugin-mutants
    mise x -- cargo xtask verify mutants

plugin-mutants:
    mise x -- cargo xtask verify plugin-mutants

web-mutants:
    mise x -- cargo xtask verify web-mutants

console-mutants:
    mise x -- cargo xtask verify console-mutants

console-browser:
    mise x -- cargo xtask console-browser

evidence:
    mise x -- cargo xtask evidence

release-check: check security package-inputs lab browser deployment proof miri fuzz mutants web-mutants console-mutants console-browser evidence

package output:
    mise x -- cargo xtask package --output {{ quote(output) }}

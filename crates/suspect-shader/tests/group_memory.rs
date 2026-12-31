//! What one lane writes into group memory another sees behind a barrier alone (`GroupMemoryBarrier*`, `AllMemoryBarrier*`). Our own programs
//! (`shaders/replace`) are looked through for a place that is written and, further down, read with none between.
//!
//! It goes by the text: which lane writes and which reads it does not know, nor what a loop reads of its turn before, nor the order in which functions are
//! called. What stands in a function of one line (`uint get(uint i) { return words[i]; }`) counts for the program as a whole: one that writes and reads the
//! same memory has a barrier somewhere.

use std::path::Path;

/// File, group memory, and why it may read it so.
const LEFT: [(&str, &str, &str); 2] = [
    (
        "559d9f0184e15fe3.compute.hlsl",
        "_67",
        "the one lane that writes it reads it there, the others behind the barrier",
    ),
    (
        "a1bf269d5b19f025.compute.hlsl",
        "lds",
        "between the barriers one lane alone adds the sums up, and reads what it wrote itself",
    ),
];

/// Whether `text` writes and whether it reads `name`. (`+=` and the atomic operations are writes: what they read is in order by itself.)
fn uses(text: &str, name: &str) -> [bool; 2] {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut found = [false; 2];
    for (at, _) in text.match_indices(name) {
        let (before, mut behind) = (&text[..at], &text[at + name.len()..]);
        if before.ends_with(word) || behind.starts_with(word) {
            continue;
        }
        // Past its indices and the part of a vector.
        loop {
            behind = behind.trim_start();
            if behind.starts_with('[') {
                let mut open = 0;
                let end = behind.find(|c: char| {
                    open += i32::from(c == '[') - i32::from(c == ']');
                    open == 0
                });
                behind = end.map_or("", |end| &behind[end + 1..]);
            } else if let Some(part) = behind.strip_prefix('.') {
                behind = part.trim_start_matches(word);
            } else {
                break;
            }
        }
        let set = behind.trim_start_matches(['+', '-', '*', '/', '%', '&', '|', '^']);
        let atomic = before.trim_end().strip_suffix('(').is_some_and(|b| {
            b.rsplit(|c| !word(c))
                .next()
                .unwrap()
                .starts_with("Interlocked")
        });
        let writes = atomic || set.starts_with('=') && !set.starts_with("==");
        found[usize::from(!writes)] = true;
    }
    found
}

/// The group memory of a program that is read behind a write with no barrier between.
fn unfenced(source: &str) -> Vec<String> {
    let lines: Vec<&str> = source
        .lines()
        .map(|l| l.split("//").next().unwrap())
        .collect();
    let is_barrier = |l: &str| l.contains("GroupMemoryBarrier") || l.contains("AllMemoryBarrier");
    let names = lines
        .iter()
        .filter_map(|l| l.trim_start().strip_prefix("groupshared "))
        .map(|l| {
            let name = l.split(['[', ';']).next().unwrap();
            name.split_whitespace().last().unwrap()
        });
    names
        .filter(|name| {
            let (mut waits, mut anywhere) = (false, [false; 2]);
            for line in lines
                .iter()
                .filter(|l| !l.trim_start().starts_with("groupshared "))
            {
                // (A function's body is indented.)
                let helper = !line.starts_with(char::is_whitespace);
                for text in line.split(';') {
                    if is_barrier(text) {
                        waits = false;
                    }
                    let [writes, reads] = uses(text, name);
                    anywhere = [anywhere[0] | writes, anywhere[1] | reads];
                    if !helper && reads && waits {
                        return true;
                    }
                    waits |= !helper && writes;
                }
            }
            anywhere == [true; 2] && !lines.iter().any(|l| is_barrier(l))
        })
        .map(str::to_owned)
        .collect()
}

#[test]
fn what_a_lane_writes_for_the_others_is_read_behind_a_barrier() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace");
    let mut found = Vec::new();
    for file in std::fs::read_dir(folder).unwrap().flatten() {
        let name = file.file_name().into_string().unwrap();
        if name.ends_with(".hlsl") || name.ends_with(".hlsli") {
            let source = std::fs::read_to_string(file.path()).unwrap();
            found.extend(
                unfenced(&source)
                    .into_iter()
                    .map(|memory| (name.clone(), memory)),
            );
        }
    }
    found.sort();
    let left: Vec<_> = LEFT
        .iter()
        .map(|(file, memory, _)| (file.to_string(), memory.to_string()))
        .collect();
    assert_eq!(
        found, left,
        "left: read with no barrier behind a write; right: those known (one that is not found any more goes out of `LEFT`)"
    );
}

#[test]
fn a_barrier_counts_where_it_stands_between() {
    let program = |body: &str| {
        unfenced(&format!(
            "groupshared uint a[4];\ngroupshared uint2 b;\nuint get(uint i) {{ return a[i]; }}\nvoid main()\n{{\n{body}\n}}\n"
        ))
    };
    assert_eq!(program("    a[i[0]] = 1u;\n    x = a[1];"), ["a"]);
    assert_eq!(
        program(
            "    if (c) { InterlockedOr(a[0], 1u); } // GroupMemoryBarrier();\n    x = a[1] == 2u;"
        ),
        ["a"]
    );
    assert_eq!(
        program(
            "    GroupMemoryBarrierWithGroupSync();\n    b.x = 1u;\n    x = b.y;\n    GroupMemoryBarrierWithGroupSync();"
        ),
        ["b"]
    );
    assert_eq!(program("    a[0] = 1u;\n    x = get(0u);"), ["a"]);
    assert!(program("    a[0] = 1u; GroupMemoryBarrierWithGroupSync(); x = a[0];").is_empty());
    assert!(
        program("    a[0] = 1u;\n    AllMemoryBarrierWithGroupSync();\n    x = get(0u);")
            .is_empty()
    );
    assert!(
        program(
            "    GroupMemoryBarrierWithGroupSync();\n    x = b.x;\n    b.x = 1u;\n    y = b_x + 1u;"
        )
        .is_empty()
            && program("    b.x += 1u;").is_empty()
    );
}

// The walks the explorer found (`fs_walk.js`), each kept as the ops its steps printed, which
// `fs_walk.js`'s `replay` runs again by their labels rather than by the seed's draws, so a change
// to the draws, or to the lists they pick from, leaves each the walk it was. Each names the seed
// the explorer walked, its steps that mattered and why, and its ops up to the last of them. A
// walk the explorer finds joins here once its difference is fixed or named in `FINDINGS`, its ops
// taken from what it printed.

/** @type {Array<import('./fs_walk.js').Found>} */
export const FOUND = [
	{
		name: 'copy_a_directory_onto_an_entry',
		seed: 7,
		steps: [
			{
				at: 5,
				why: "a `copy` onto a link out of the root: Node's module lost data copying a directory onto an entry, and a copy of a missing source that truncated a link's target broke the invariant on `side.txt`"
			},
			{ at: 10, why: "both ends refused: Node's module named the destination's error first" }
		],
		ops: [
			'h0 open_write "{side}" {"create":false}',
			'h0 mkdir "../side.txt" recursive',
			'h0 exists "d"',
			'h0 list "ln_d/f"',
			'h0 dir "a"',
			'h0 copy "d/g" "abs" follow',
			'h0 read_text ".."',
			'h0 symlink "dangle" "."',
			'h0 symlink "d/f" "."',
			'h0 dir "ln_d/f"',
			'h0 copy "" "ln_d/f"'
		]
	},
	{
		name: 'create_new_on_a_link_that_fails',
		seed: 10,
		steps: [
			{ at: 3, why: 'a `create_new` write on a looping link: Node `io_error`, gro `ok`' },
			{ at: 4, why: "a read-only handle's op that changed nothing, as a mutant had it" },
			{ at: 21, why: "a read-only handle's op that wrote, as a mutant had it" }
		],
		ops: [
			'h0 readonly as h0',
			'h0 read_link "d/g"',
			'h0 stat "e/h" nofollow',
			'h0 write "loop" "" create_new',
			'h0 rename "a/x" "d"',
			'h0 mkdir ".." exists_ok',
			'h0 set_times "d"',
			'h0 open_write "dangle" {"create":false,"follow":true}',
			'h0 list "d/.."',
			'h0 mkdir "ln_f"',
			'h0 symlink "a" "{side}"',
			'h0 open_write "d/.." {"create":"new"}',
			'h0 dir "d/f"',
			'h0 stat "loop"',
			'h0 write "a" "a longer text of the walk" atomic',
			'h0 remove "ln_d/g" recursive',
			'h0 exists "b"',
			'h0 open_write "d/f" {"create":"new"}',
			'h0 list "d/"',
			'h0 copy "dangle" "a"',
			'h0 rename "dangle" "d/f"',
			'h0 remove "d/f" recursive'
		]
	},
	{
		name: 'copy_recursive_into_a_directory_beneath',
		seed: 15,
		steps: [
			{ at: 27, why: 'a recursive copy into a directory there failed `already_exists` on gro' }
		],
		ops: [
			'h0 stat "d/g" nofollow',
			'h0 dir "d/f"',
			'h0 read_text "a"',
			'h0 exists "e/h"',
			'h0 remove "ln_d"',
			'h0 stat "ln_d/g"',
			'h0 mkdir "d/../b"',
			'h0 copy "e/h" "dangle" recursive',
			'h0 readonly as h8',
			'h0 stat "e/h"',
			'h0 dir "dangle"',
			'h0 mkdir "e/h" recursive',
			'h8 write "ln_d/g" "hello" create_new',
			'h0 set_times "e"',
			'h0 dir "d/f"',
			'h0 open_read "d"',
			'h0 copy "ln_d/g" "abs"',
			'h0 symlink "d/f" "nowhere"',
			'h8 exists "d/g"',
			'h0 symlink "d/" "d/f"',
			'h0 write "../side.txt" "hello" create_new',
			'h8 remove "abs"',
			'h0 write "d" "" create_new',
			'h0 open_write "ln_d" {"append":true,"follow":true} as f23',
			'h0 remove "" missing_ok',
			'h0 remove "ln_d/f"',
			'h0 open_write ".." {"create":"new"}',
			'h0 copy "ln_d" "d/f" recursive'
		]
	},
	{
		name: 'set_mode_through_a_link_out',
		seed: 17,
		steps: [
			{
				at: 15,
				why: "a `set_mode` through a link out of the root changed `side.txt`'s mode, as a mutant had it, caught by the invariant"
			}
		],
		ops: [
			'h0 copy "b" "../side.txt" recursive',
			'h0 copy "loop" "ln_d/f" recursive',
			'h0 copy "d/g" "up"',
			'h0 list "../side.txt"',
			'h0 list "b"',
			'h0 set_mode "e/h" 644',
			'h0 open_write "a" {"create":false} as f6',
			'f6 kept_write "hello"',
			'h0 stat "b"',
			'h0 remove "ln_f" missing_ok',
			'h0 open_write "e/h" {"create":false}',
			'h0 stat "d/g" nofollow',
			'f6 kept_write "hello"',
			'h0 write "e/h" "a longer text of the walk" atomic',
			'h0 open_write "dangle" {"follow":true} as f14',
			'h0 set_mode "abs" 644'
		]
	},
	{
		name: 'copy_recursive_over_a_file_held_open',
		seed: 40,
		steps: [
			{
				at: 5,
				why: "a `set_times` through a link out of the root changed `side.txt`'s modification time, as a mutant had it, its only catch"
			},
			{
				at: 29,
				why: "a kept file written after a recursive copy over it: Node's `cp` unlinked the file, gro rewrote it in place"
			}
		],
		ops: [
			'h0 set_mode ".." 644',
			'h0 remove "loop"',
			'h0 open_write "e" {} as f2',
			'h0 open_write "a" {"create":"new"}',
			'h0 open_write "d" {"append":true}',
			'h0 set_times "up"',
			'h0 mkdir "ln_d" recursive',
			'h0 exists "missing/x"',
			'h0 copy "missing/x" "ln_d"',
			'h0 open_read "abs"',
			'h0 write "d/f" "a longer text of the walk" create_new',
			'h0 open_write "ln_f" {"create":false,"follow":true} as f11',
			'h0 exists "e"',
			'h0 list "d"',
			'f11 close',
			'h0 open_write "{side}" {"create":"new"}',
			'h0 open_write "../side.txt" {"append":true}',
			'h0 copy "up" "d/f" recursive',
			'h0 write "d/f" "" atomic',
			'h0 copy "d/f" "e" recursive',
			'h0 list ".."',
			'h0 stat "ln_f" nofollow',
			'h0 write "b" "a longer text of the walk" create_new',
			'h0 write "a/x" "a longer text of the walk" create_new',
			'h0 open_read ""',
			'f2 kept_write ""',
			'f2 kept_write ""',
			'h0 mkdir "" exists_ok',
			'h0 open_write "../side.txt" {}',
			'f2 kept_write "a longer text of the walk"'
		]
	},
	{
		name: 'copy_a_dangling_link_beneath_a_file',
		seed: 62,
		steps: [
			{
				at: 7,
				why: 'a recursive copy of a dangling link beneath a file: Node `not_a_directory`, gro `already_exists`'
			}
		],
		ops: [
			'h0 mkdir "a/x" exists_ok',
			'h0 list "d"',
			'h0 readonly as h2',
			'h0 set_times "ln_d/g"',
			'h0 write "up" "a longer text of the walk" create_new',
			'h0 exists "d/.."',
			'h0 exists "e/h"',
			'h0 copy "dangle" "a/x" recursive'
		]
	},
	{
		name: 'copy_a_dangling_link_onto_a_link',
		seed: 72,
		steps: [
			{ at: 4, why: 'a recursive copy of a dangling link onto a link, once a rule' },
			{
				at: 22,
				why: 'a nested copy that climbed out left an entry in `scratch/`, as a mutant had it'
			},
			{
				at: 37,
				why: 'a recursive copy of a dangling link onto a link out of the root, once a rule'
			}
		],
		ops: [
			'h0 symlink "d/../b" "ln_d"',
			'h0 remove "d" recursive',
			'h0 remove "abs/" missing_ok',
			'h0 stat "b"',
			'h0 copy "dangle" "ln_d" recursive',
			'h0 set_mode "ln_d/g" 644',
			'h0 read_text "d/f"',
			'h0 write "dangle" "a longer text of the walk" atomic',
			'h0 copy "dangle" "d/../b"',
			'h0 symlink "e/h" "d/f"',
			'h0 set_mode "a" 700',
			'h0 exists "d/"',
			'h0 mkdir "ln_f" exists_ok',
			'h0 remove "e" recursive',
			'h0 stat "e"',
			'h0 set_mode "a/x" 644',
			'h0 exists "b"',
			'h0 rename "ln_d/f" "a"',
			'h0 dir "loop/"',
			'h0 rename ".." "d/g"',
			'h0 write "ln_f" "x" create_new',
			'h0 stat "e" nofollow',
			'h0 copy "dangle" "d/g" recursive',
			'h0 remove "d/f"',
			'h0 read_link "abs"',
			'h0 read_link "a"',
			'h0 mkdir "d/g" exists_ok',
			'h0 dir "loop"',
			'h0 sync',
			'h0 symlink "ln_f" "nowhere"',
			'h0 mkdir "ln_d/g" exists_ok',
			'h0 open_write "d" {"create":"new"}',
			'h0 mkdir "d/f"',
			'h0 symlink "loop/" "ln_d"',
			'h0 stat "ln_d"',
			'h0 sync',
			'h0 rename "missing/x" "../side.txt"',
			'h0 copy "dangle" "up" recursive'
		]
	},
	{
		name: 'copy_a_directory_onto_a_link_out',
		seed: 116,
		steps: [
			{
				at: 23,
				why: 'a copy onto a link out of the root truncated `side.txt`, as a mutant had it, caught by the invariant'
			}
		],
		ops: [
			'h0 copy "ln_d/f" "a" recursive',
			'h0 mkdir ".."',
			'h0 exists "ln_d"',
			'h0 dir "loop"',
			'h0 sync',
			'h0 dir "dangle"',
			'h0 mkdir "ln_d/g" exists_ok',
			'h0 write "d/g" ""',
			'h0 write "d/f" "a longer text of the walk" atomic',
			'h0 readonly as h9',
			'h0 set_mode "ln_d/g" 444',
			'h0 open_write "dangle" {"create":false,"follow":true}',
			'h0 stat "ln_d"',
			'h9 write "up" "hello"',
			'h9 read_text "ln_d"',
			'h0 copy "a" "ln_d/f"',
			'h0 stat "ln_d/f" nofollow',
			'h0 mkdir "e/h" recursive',
			'h0 open_write "a" {"create":"new"}',
			'h0 open_write "d/f" {"create":false} as f19',
			'h0 stat "d"',
			'h0 stat "e"',
			'h0 remove "b" missing_ok',
			'h0 copy "e/h" "abs" follow'
		]
	},
	{
		name: 'copy_a_file_link_into_a_directory_beneath',
		seed: 353,
		steps: [
			{
				at: 22,
				why: 'a recursive copy of a link to a file into a directory there failed `already_exists` on gro'
			}
		],
		ops: [
			'h0 symlink "dangle" "d/f"',
			'h0 mkdir "missing/x" exists_ok',
			'h0 exists "ln_f"',
			'h0 exists "ln_f"',
			'h0 write "loop/" "a longer text of the walk" create_new',
			'h0 rename "a" "ln_d/f"',
			'h0 sync',
			'h0 read_link "d"',
			'h0 copy "ln_d" ".."',
			'h0 remove "ln_d/g" missing_ok',
			'h0 set_times "d"',
			'h0 sync',
			'h0 rename "b" "d/f"',
			'h0 open_write "d/f" {"create":"new"}',
			'h0 set_mode "d" 600',
			'h0 read_text "d/f"',
			'h0 set_times "dangle/"',
			'h0 mkdir "ln_f"',
			'h0 open_read "ln_d"',
			'h0 open_write "dangle" {"create":false,"follow":true}',
			'h0 mkdir "b" exists_ok',
			'h0 stat "d/g"',
			'h0 copy "ln_f" "d/g" recursive'
		]
	},
	{
		name: 'copy_to_a_slashed_link',
		seed: 354,
		steps: [
			{
				at: 1,
				why: 'a copy to a link out of the root named with `/`: Node `outside_root`, gro `is_a_directory`'
			}
		],
		ops: ['h0 mkdir "dangle" exists_ok', 'h0 copy "a" "up/"']
	},
	{
		name: 'atomic_write_to_a_slashed_link',
		seed: 781,
		steps: [
			{
				at: 33,
				why: 'an atomic write to a link to a directory named with `/`: Node `is_a_directory`, gro `not_found`'
			}
		],
		ops: [
			'h0 open_write "d" {}',
			'h0 dir "a"',
			'h0 open_read "dangle"',
			'h0 dir "ln_d" as h3',
			'h0 open_write "ln_d/" {}',
			'h0 mkdir "d/" recursive',
			'h0 list "d/g"',
			'h0 exists "ln_d"',
			'h0 mkdir "a" exists_ok',
			'h3 open_write "ln_f/" {"append":true}',
			'h3 mkdir "abs" exists_ok',
			'h0 exists "d/f"',
			'h0 mkdir "dangle"',
			'h0 write "ln_d/f" "x"',
			'h3 read_link "d/g"',
			'h0 stat "e/h"',
			'h0 set_times "e/h"',
			'h0 read_link "ln_f"',
			'h3 open_write "e/h" {}',
			'h0 read_text "ln_f"',
			'h0 set_mode "d" 755',
			'h0 sync',
			'h0 remove "d" recursive',
			'h3 rename "d/.." "e/h"',
			'h0 open_write "ln_d/g" {"create":"new"}',
			'h3 exists "ln_d/"',
			'h0 remove "ln_f/"',
			'h3 list "ln_d/f"',
			'h0 write "e/h" "hello" atomic',
			'h0 write "d/g" "hello"',
			'h0 remove "d/" missing_ok',
			'h0 write "e/h" "a longer text of the walk" create_new',
			'h0 sync',
			'h3 write "ln_d/" "x" atomic'
		]
	},
	{
		name: 'copy_a_dangling_link_to_a_slashed_link',
		seed: 831,
		steps: [
			{
				at: 23,
				why: 'a recursive copy to a link out of the root named with `/`: Node `not_a_directory`, gro `outside_root`'
			}
		],
		ops: [
			'h0 remove "ln_d"',
			'h0 write "" "" atomic',
			'h0 copy "" "d/f" recursive',
			'h0 mkdir "loop/" exists_ok',
			'h0 copy "ln_f" "ln_d/g" recursive',
			'h0 copy "e/h" "d/f"',
			'h0 mkdir "up/" exists_ok',
			'h0 open_write "b" {} as f7',
			'h0 open_write "e" {"create":"new"} as f8',
			'h0 stat "ln_d/g"',
			'h0 write "d" "hello" atomic',
			'h0 stat "ln_d/f"',
			'h0 remove "b"',
			'h0 exists "ln_f"',
			'h0 mkdir "abs"',
			'h0 stat "e/h" nofollow',
			'h0 set_times "d/f"',
			'h0 remove "a" missing_ok',
			'f8 close',
			'h0 stat "dangle/"',
			'h0 sync',
			'h0 dir "missing/x"',
			'h0 copy "e" "ln_d/g"',
			'h0 copy "ln_f" "up/" recursive'
		]
	},
	{
		name: 'rename_two_ends_refused',
		seed: 2087,
		steps: [
			{
				at: 19,
				why: 'a rename both of whose ends are refused: Node `not_a_directory`, gro `not_found`'
			}
		],
		ops: [
			'h0 mkdir "ln_f" exists_ok',
			'h0 read_text "a/x"',
			'h0 mkdir "ln_d/f"',
			'h0 open_write "d/.." {}',
			'h0 mkdir "dangle/" recursive',
			'h0 mkdir "e"',
			'h0 stat "ln_d" nofollow',
			'h0 open_write "d" {"create":"new"}',
			'h0 copy ".." "ln_d/f" recursive',
			'h0 dir "ln_d/f"',
			'h0 open_write "d/f" {"append":true} as f10',
			'h0 copy "abs" "ln_f/"',
			'h0 list "d"',
			'h0 remove "up/" recursive',
			'h0 read_link "a"',
			'h0 copy "d" "ln_f" follow recursive',
			'h0 write "d" "hello" create_new',
			'h0 dir "d/g"',
			'h0 write "loop/" "hello"',
			'h0 rename "missing/x" "ln_d/f"'
		]
	},
	{
		name: 'a_handle_on_a_failing_link',
		seed: 11380,
		steps: [
			{
				at: 24,
				why: "a narrowed handle's write outside its directory, as a mutant had it, caught by the narrowed handle's invariant"
			},
			{
				at: 33,
				why: '`sync` through a handle on a link that fails: Node `io_error`, gro `outside_root`'
			}
		],
		ops: [
			'h0 open_write "d/g" {"append":true} as f0',
			'h0 read_link "loop/"',
			'h0 copy "dangle" "d/" recursive',
			'h0 remove "ln_f/"',
			'h0 remove "d/f"',
			'h0 set_times "d/g"',
			'h0 write "e/h" "hello" atomic',
			'h0 symlink "missing/x" "../side.txt"',
			'h0 open_read "d/f"',
			'h0 stat "d/"',
			'h0 write "d/f" "x" create_new',
			'h0 open_write "e" {} as f11',
			'h0 readonly as h12',
			'h0 write "ln_d/f" "hello" atomic',
			'h0 write "abs/" "hello" atomic',
			'f0 kept_write "x"',
			'h0 dir "ln_d" as h16',
			'h0 set_times "e/h"',
			'h12 open_write "e/h" {"create":"new"}',
			'h0 stat "ln_f"',
			'h0 read_text "ln_d"',
			'h0 remove "d/f" recursive',
			'h0 open_read ".."',
			'h12 write "d/g" "" create_new',
			'h16 write "b" "a longer text of the walk" atomic',
			'h16 symlink "ln_d/g" "a"',
			'h0 set_mode "ln_d/g" 755',
			'h0 remove "d" recursive',
			'h0 remove "ln_d/f" recursive',
			'h0 remove "ln_d/f" missing_ok',
			'h0 set_times "ln_d/g"',
			'h12 write "b" "" create_new',
			'h0 copy "ln_d" "d" recursive',
			'h16 sync'
		]
	},
	{
		name: 'the_own_directory_of_a_gone_handle',
		seed: 12958,
		steps: [
			{
				at: 35,
				why: "an op on `''` through a handle whose directory is gone: Node `not_found`, gro `ok`"
			}
		],
		ops: [
			'h0 read_text "up"',
			'h0 read_link "ln_d/f"',
			'h0 mkdir "ln_f"',
			'h0 open_write "d/f" {"create":"new"}',
			'h0 open_write "d" {"append":true}',
			'h0 stat "d" nofollow',
			'h0 open_write "d/" {"append":true}',
			'h0 rename "d" "b"',
			'h0 copy "dangle" "ln_f"',
			'h0 stat "e" nofollow',
			'h0 read_link "dangle"',
			'h0 copy "ln_f" "up" follow',
			'h0 set_times "ln_d/g"',
			'h0 open_write "e" {"create":false}',
			'h0 read_link "../side.txt"',
			'h0 stat "loop"',
			'h0 read_link "a"',
			'h0 remove "a" recursive',
			'h0 mkdir "dangle"',
			'h0 remove "d/.." missing_ok',
			'h0 list "d/g"',
			'h0 dir "d/../b" as h21',
			'h0 write "d" "" atomic',
			'h0 remove "d/../b" recursive',
			'h0 remove "../side.txt"',
			'h0 mkdir "ln_d/g"',
			'h0 mkdir "d/g" exists_ok',
			'h21 dir "{side}"',
			'h0 list "ln_d/f"',
			'h21 write "b" "x"',
			'h21 dir "d"',
			'h0 set_times "ln_f"',
			'h21 remove "a" recursive',
			'h21 symlink "d/" "d/f"',
			'h0 write "a/x" ""',
			'h21 symlink "" "ln_d"'
		]
	},
	{
		name: 'copy_a_dangling_link_to_a_file_slashed',
		seed: 16684,
		steps: [
			{
				at: 31,
				why: 'a recursive copy of a dangling link to a file named with `/`: Node `not_a_directory`, gro `already_exists`'
			}
		],
		ops: [
			'h0 remove "a/x"',
			'h0 open_write "missing/x" {"create":"new"}',
			'h0 mkdir "ln_d" exists_ok',
			'h0 write "d" "hello" atomic',
			'h0 stat "{side}"',
			'h0 remove "d" recursive',
			'h0 open_read "ln_d"',
			'h0 stat "b"',
			'h0 stat "ln_d/g"',
			'h0 symlink "dangle" "ln_d"',
			'h0 stat "d/g" nofollow',
			'h0 remove "d/f" recursive',
			'h0 open_write "e" {"create":"new"} as f12',
			'h0 list "d"',
			'h0 read_link "e/h"',
			'h0 open_read "e" as f15',
			'h0 remove "up"',
			'h0 list "a/x"',
			'h0 copy ".." "ln_d"',
			'h0 mkdir "e" recursive',
			'h0 symlink ".." ".."',
			'h0 open_write "e" {"create":false} as f21',
			'h0 write "ln_d" "x" follow',
			'h0 open_write "" {"create":"new"}',
			'h0 exists "b"',
			'h0 write "d/f" "x" create_new',
			'h0 copy "d" "d/"',
			'h0 remove "a"',
			'h0 copy "e/h" "d"',
			'h0 mkdir "dangle" recursive',
			'h0 write "ln_d/g" "hello"',
			'h0 copy "dangle" "d/" recursive'
		]
	},
	{
		name: 'a_slashed_write_through_a_failing_link',
		seed: 16880,
		steps: [
			{
				at: 15,
				why: 'a write to a link out of the root named with `/`: Node `outside_root`, gro `is_a_directory`'
			}
		],
		ops: [
			'h0 read_link "d"',
			'h0 write "ln_d" "x" atomic',
			'h0 mkdir "ln_d/g" exists_ok',
			'h0 stat "b"',
			'h0 read_link "a"',
			'h0 open_read "../side.txt"',
			'h0 remove "e/h" missing_ok',
			'h0 sync',
			'h0 open_write "b" {} as f8',
			'h0 remove "d" recursive',
			'h0 set_mode "d" 600',
			'h0 symlink "d" "{side}"',
			'h0 stat "a"',
			'f8 close',
			'h0 list "dangle"',
			'h0 write "d/" ""'
		]
	},
	{
		name: 'copy_names_its_destination',
		seed: 0,
		steps: [
			{
				at: 13,
				why: 'a recursive copy onto a looping link, whose error names `to`: a revert of that naming is caught here'
			}
		],
		ops: [
			'h0 open_write "d/../b" {} as f0',
			'h0 read_text "missing/x"',
			'h0 exists "d/f"',
			'h0 symlink "loop" "nowhere"',
			'h0 open_read "ln_d/f" as f4',
			'h0 remove "dangle" recursive',
			'h0 symlink "{side}" "a"',
			'h0 stat "ln_f/" nofollow',
			'h0 open_read "a/x"',
			'h0 write "ln_d" "hello" atomic',
			'h0 set_mode "e/h" 644',
			'h0 sync',
			'f4 close',
			'h0 copy "ln_d/f" "loop" follow recursive'
		]
	}
];

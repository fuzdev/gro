// answers each question `shell.py` asks, as the two programs it starts do: one
// that inherits its streams, so stays in the run's process group, and one
// that's captured, which leads a group of its own
import { fs } from '@fuzdev/gro/fs.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';

const python3 = spawn.program('python3');
// neither ends before the run does
void python3.run(['-I', 'answers.py', 'shared']);
void python3.out(['-I', 'answers.py', 'captured']);

const out = await fs.open_dir(`${fs.project.path}/out`);
let answered;
while (true) {
	const asked = await out.read_text('asked');
	if (asked !== answered) {
		await out.write('run.answer', asked);
		answered = asked;
	}
	await new Promise((resolve) => setTimeout(resolve, 10));
}

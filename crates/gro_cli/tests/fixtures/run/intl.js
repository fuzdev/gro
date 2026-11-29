// what `Intl` and `Temporal` answer from the ICU data linked into V8, each call naming its
// locale and time zone, so the host's never reach it
const lines = [];
const check = (name, value) => lines.push(`${name}=${JSON.stringify(value)}`);

const month = (locale) =>
	new Intl.DateTimeFormat(locale, { month: 'long', timeZone: 'UTC' }).format(0);
check('date', new Intl.DateTimeFormat('en-US', { timeZone: 'UTC' }).format(0));
check('months', ['fr-FR', 'ja-JP', 'ar-EG'].map(month));
check(
	'tokyo_hour',
	new Intl.DateTimeFormat('en-US', {
		hour: 'numeric',
		hourCycle: 'h23',
		timeZone: 'Asia/Tokyo'
	}).format(0)
);
check(
	'numbers',
	['de-DE', 'hi-IN'].map((locale) => new Intl.NumberFormat(locale).format(1234567.891))
);
check('plural', new Intl.PluralRules('ar-EG').select(2));
check(
	'collation',
	['de', 'sv'].map((locale) => ['z', 'ä', 'a'].sort(new Intl.Collator(locale).compare))
);
check(
	'segments',
	Array.from(
		new Intl.Segmenter('ja', { granularity: 'word' }).segment('今日は晴れ'),
		(s) => s.segment
	)
);
check('region', new Intl.DisplayNames('en', { type: 'region' }).of('JP'));
check('supported_locales', Intl.DateTimeFormat.supportedLocalesOf(['fr', 'ja', 'ar', 'zz']));
check(
	'supported_values',
	[
		['calendar', 'japanese'],
		['collation', 'phonebk'],
		['currency', 'JPY'],
		['numberingSystem', 'arab'],
		['timeZone', 'Asia/Tokyo'],
		['unit', 'kilometer']
	].map(([key, value]) => Intl.supportedValuesOf(key).includes(value))
);

check('temporal_now', Object.getOwnPropertyNames(Temporal.Now).sort());
check('temporal_instant', Temporal.Now.instant() instanceof Temporal.Instant);
check(
	'temporal_zoned',
	Temporal.Instant.fromEpochMilliseconds(0).toZonedDateTimeISO('Asia/Tokyo').toString()
);
check('temporal_add', Temporal.PlainDate.from('2024-02-29').add({ years: 1 }).toString());
const date = Temporal.PlainDate.from('2024-01-15');
check('temporal_locale', date.toLocaleString('de-DE', { month: 'long', day: 'numeric' }));
check('temporal_era', date.withCalendar('japanese').era);

console.log(lines.join('\n'));

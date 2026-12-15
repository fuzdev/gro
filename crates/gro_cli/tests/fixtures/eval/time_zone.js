// the time zone as `Date` and `Intl` read it
export default {
	date: `${new Date(0)}`,
	offset: new Date(0).getTimezoneOffset(),
	intl: new Intl.DateTimeFormat().resolvedOptions().timeZone,
	local: new Date(0).toLocaleString(),
	instant_local: Temporal.Instant.fromEpochMilliseconds(0).toLocaleString()
};

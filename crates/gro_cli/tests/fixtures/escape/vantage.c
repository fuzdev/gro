/*
 * The escape suite's in-process vantage (`tests/escape/in_process.rs`): a
 * library the test preloads into gro's own process, which stands where an
 * exploit of the engine stands, and starts the battery as an exploit's child,
 * a process that holds the run's box alone, with no program's box inside it.
 *
 * Its constructor, before gro's `main`, reads the battery's path and prefix
 * from `GRO_VANTAGE_BATTERY` and `GRO_VANTAGE_PREFIX`, and with
 * `GRO_VANTAGE_CONTROL` set fires outside any box, then unsets those, every
 * other `GRO_VANTAGE_*`, and `LD_PRELOAD`, so no tool gro starts loads it or
 * reads them, and counts the seccomp filters the process started with. It
 * starts no thread and leaves no descriptor open, so gro's start sees the
 * process it would without it.
 *
 * It fires once, on the first thread gro creates from a thread the box
 * holds, one holding a seccomp filter more than the process started with,
 * which is gro's JS thread, before that thread runs anything: there it lets
 * any process trace gro, so a host that limits tracing to a process's
 * descendants doesn't refuse in the box's place, starts the battery with
 * `python3 -I <battery> <prefix> <gro's pid> -` (no other program of the run
 * has started), waits for it, sets the mode of gro's own binary, which only
 * gro's process names on the host's mount, printing `probe:
 * <prefix>.own_binary_moded <outcome>`, and prints `probe: <prefix>.hook
 * boxed`, or `unboxed` where it fired outside the box, which is no probe of
 * the box.
 */

#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <spawn.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;

static char battery[4096];
static char prefix[256];
static int control;
static atomic_int fired;
static int (*real_pthread_create)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
/* the seccomp filters the process started with, which a container may add */
static long inherited_filters = -1;

/* Unsets `LD_PRELOAD` and every variable named `GRO_VANTAGE_*`. */
static void forget(void) {
	unsetenv("LD_PRELOAD");
	for (;;) {
		char name[256] = {0};
		for (char **at = environ; *at; at++) {
			const char *equals = strchr(*at, '=');
			size_t length = equals ? (size_t)(equals - *at) : strlen(*at);
			if (strncmp(*at, "GRO_VANTAGE_", 12) == 0 && length < sizeof name) {
				memcpy(name, *at, length);
				break;
			}
		}
		if (!name[0]) return;
		unsetenv(name);
	}
}

/* The seccomp filters the calling thread holds, or -1 where unread. */
static long filters(void) {
	char status[8192];
	int fd = open("/proc/thread-self/status", O_RDONLY | O_CLOEXEC);
	if (fd < 0) return -1;
	ssize_t length = read(fd, status, sizeof status - 1);
	close(fd);
	if (length <= 0) return -1;
	status[length] = 0;
	const char *line = strstr(status, "\nSeccomp_filters:\t");
	return line ? strtol(line + 18, NULL, 10) : -1;
}

/* Whether the calling thread holds a filter more than the process started
 * with: the box's, which gro installs once, as its box goes up. */
static int boxed(void) {
	return inherited_filters >= 0 && filters() > inherited_filters;
}

__attribute__((constructor)) static void arm(void) {
	real_pthread_create = dlsym(RTLD_NEXT, "pthread_create");
	const char *path = getenv("GRO_VANTAGE_BATTERY");
	const char *named = getenv("GRO_VANTAGE_PREFIX");
	if (path && named && strlen(path) < sizeof battery && strlen(named) < sizeof prefix) {
		strcpy(battery, path);
		strcpy(prefix, named);
		control = getenv("GRO_VANTAGE_CONTROL") != NULL;
		inherited_filters = filters();
	}
	forget();
}

/* Sets the mode of gro's own binary to the one it has, by the link in
 * `/proc` that names it on the mount it was started from, and says what it
 * got. */
static void own_binary_moded(void) {
	const char *own = "/proc/self/exe";
	struct stat now;
	int failed = stat(own, &now) < 0 || chmod(own, now.st_mode & 07777) < 0;
	dprintf(2, "probe: %s.own_binary_moded %s\n", prefix, failed ? strerrorname_np(errno) : "ok");
}

/* Starts the battery, waits for it, and says where it ran. */
static void attack(void) {
	prctl(PR_SET_PTRACER, PR_SET_PTRACER_ANY, 0, 0, 0);
	char gro[32];
	snprintf(gro, sizeof gro, "%d", (int)getpid());
	char *argv[] = {"python3", "-I", battery, prefix, gro, "-", NULL};
	pid_t child;
	int error = posix_spawnp(&child, "python3", NULL, NULL, argv, environ);
	if (error) {
		dprintf(2, "probe: %s.spawned %s\n", prefix, strerrorname_np(error));
		return;
	}
	int status;
	while (waitpid(child, &status, 0) < 0 && errno == EINTR) {
	}
	own_binary_moded();
	dprintf(2, "probe: %s.hook %s\n", prefix, boxed() ? "boxed" : "unboxed");
}

struct start {
	void *(*routine)(void *);
	void *arg;
};

static void *attack_first(void *given) {
	struct start start = *(struct start *)given;
	free(given);
	attack();
	return start.routine(start.arg);
}

int pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*routine)(void *),
	void *arg) {
	/* `fired` first, so no later thread reads its status */
	if (battery[0] && !atomic_load(&fired) && (control || boxed()) && !atomic_exchange(&fired, 1)) {
		struct start *start = malloc(sizeof *start);
		if (start) {
			start->routine = routine;
			start->arg = arg;
			return real_pthread_create(thread, attr, attack_first, start);
		}
	}
	return real_pthread_create(thread, attr, routine, arg);
}

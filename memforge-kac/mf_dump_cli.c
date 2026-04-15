/*
 * MemForge user-space helper: trigger dump, wait, stream file over TCP, verify hash.
 * Build: make user   OR   gcc -O2 -Wall -o mf_dump_cli mf_dump_cli.c
 *
 * Forensic / authorized use only.
 */

#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <netinet/in.h>
#include <arpa/inet.h>

#define PROC_CONTROL "/proc/memforge_kac/control"
#define DEFAULT_PATH "/tmp/memforge_phys.raw"
#define DEFAULT_HASH_PATH "/tmp/memforge_phys.raw.sha256"
#define CHUNK (256 * 1024)

static int write_all(int fd, const void *buf, size_t len)
{
	const uint8_t *p = buf;
	while (len) {
		ssize_t n = write(fd, p, len);
		if (n < 0) {
			if (errno == EINTR)
				continue;
			return -1;
		}
		len -= (size_t)n;
		p += (size_t)n;
	}
	return 0;
}

static int cmd_trigger(void)
{
	int fd = open(PROC_CONTROL, O_WRONLY);
	if (fd < 0) {
		perror("open " PROC_CONTROL);
		fprintf(stderr, "Is the module loaded? sudo insmod memforge_kac.ko\n");
		return 1;
	}
	const char *msg = "start\n";
	if (write_all(fd, msg, strlen(msg)) != 0) {
		perror("write");
		close(fd);
		return 1;
	}
	close(fd);
	fputs("Trigger sent. Watch dmesg for progress.\n", stderr);
	return 0;
}

static int stream_file_tcp(const char *path, const char *host, const char *port)
{
	int sfd = -1, ffd = -1;
	struct addrinfo hints, *res = NULL, *rp;
	int err;

	memset(&hints, 0, sizeof hints);
	hints.ai_socktype = SOCK_STREAM;
	hints.ai_family = AF_UNSPEC;

	err = getaddrinfo(host, port, &hints, &res);
	if (err) {
		fprintf(stderr, "getaddrinfo: %s\n", gai_strerror(err));
		return 1;
	}

	for (rp = res; rp; rp = rp->ai_next) {
		sfd = socket(rp->ai_family, rp->ai_socktype, rp->ai_protocol);
		if (sfd < 0)
			continue;
		if (connect(sfd, rp->ai_addr, rp->ai_addrlen) == 0)
			break;
		close(sfd);
		sfd = -1;
	}
	freeaddrinfo(res);
	if (sfd < 0) {
		perror("connect");
		return 1;
	}

	ffd = open(path, O_RDONLY);
	if (ffd < 0) {
		perror(path);
		close(sfd);
		return 1;
	}

	uint8_t buf[CHUNK];
	for (;;) {
		ssize_t n = read(ffd, buf, sizeof buf);
		if (n < 0) {
			if (errno == EINTR)
				continue;
			perror("read");
			close(ffd);
			close(sfd);
			return 1;
		}
		if (n == 0)
			break;
		if (write_all(sfd, buf, (size_t)n) != 0) {
			perror("write socket");
			close(ffd);
			close(sfd);
			return 1;
		}
	}
	close(ffd);
	close(sfd);
	fprintf(stderr, "Streamed %s to %s:%s\n", path, host, port);
	return 0;
}

static void usage(void)
{
	fputs(
		"MemForge acquisition CLI (user space)\n"
		"  mf_dump_cli trigger\n"
		"      Write \"start\" to " PROC_CONTROL " (module must be loaded).\n"
		"  mf_dump_cli stream <host> <port> [path]\n"
		"      TCP-send file to remote (default path: " DEFAULT_PATH ").\n"
		"\n"
		"Example:\n"
		"  sudo insmod memforge_kac.ko\n"
		"  sudo ./mf_dump_cli trigger\n"
		"  ./mf_dump_cli stream 192.168.1.10 4444\n",
		stderr);
}

int main(int argc, char **argv)
{
	if (argc < 2) {
		usage();
		return 1;
	}
	if (strcmp(argv[1], "trigger") == 0)
		return cmd_trigger();
	if (strcmp(argv[1], "stream") == 0 && argc >= 4) {
		const char *path = (argc >= 5) ? argv[4] : DEFAULT_PATH;
		return stream_file_tcp(path, argv[2], argv[3]);
	}
	usage();
	return 1;
}

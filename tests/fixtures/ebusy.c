/*
 * LD_PRELOAD library for tests/netns.rs. None of the drivers usable in a namespace
 * refuses a live address change, so this one pretends: the first RTM_NEWLINK that
 * sets IFLA_ADDRESS is answered with EBUSY without reaching the kernel. The second
 * one (sent while the link is down) creates the file $EBUSY_MARK and waits
 * $EBUSY_DELAY seconds before it is sent, so a test can signal the process then.
 * With $EBUSY_SECOND set to an errno, that one is answered with it instead.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>
#include <linux/netlink.h>
#include <linux/rtnetlink.h>

static int busy_reply;
static int busy_errno = EBUSY;
static unsigned busy_seq;
static int address_changes;

static int sets_address(const unsigned char *buf, size_t len)
{
    const struct nlmsghdr *h = (const void *)buf;
    if (len < NLMSG_HDRLEN || h->nlmsg_type != RTM_NEWLINK || h->nlmsg_len > len)
        return 0;
    size_t off = NLMSG_LENGTH(sizeof(struct ifinfomsg));
    while (off + RTA_LENGTH(0) <= h->nlmsg_len) {
        const struct rtattr *a = (const void *)(buf + off);
        if (a->rta_len < RTA_LENGTH(0))
            break;
        if (a->rta_type == IFLA_ADDRESS)
            return 1;
        off += RTA_ALIGN(a->rta_len);
    }
    return 0;
}

ssize_t send(int fd, const void *buf, size_t len, int flags)
{
    ssize_t (*real)(int, const void *, size_t, int) = dlsym(RTLD_NEXT, "send");
    if (sets_address(buf, len)) {
        address_changes++;
        if (address_changes == 1) {
            busy_reply = 1;
            busy_seq = ((const struct nlmsghdr *)buf)->nlmsg_seq;
            return len;
        }
        if (address_changes == 2) {
            const char *mark = getenv("EBUSY_MARK");
            const char *delay = getenv("EBUSY_DELAY");
            if (mark)
                close(open(mark, O_CREAT | O_WRONLY | O_CLOEXEC, 0600));
            struct timespec ts = { delay ? atoi(delay) : 0, 0 };
            while (nanosleep(&ts, &ts) == -1 && errno == EINTR)
                ;
            const char *second = getenv("EBUSY_SECOND");
            if (second) {
                busy_reply = 1;
                busy_errno = atoi(second);
                busy_seq = ((const struct nlmsghdr *)buf)->nlmsg_seq;
                return len;
            }
        }
    }
    return real(fd, buf, len, flags);
}

ssize_t recv(int fd, void *buf, size_t len, int flags)
{
    ssize_t (*real)(int, void *, size_t, int) = dlsym(RTLD_NEXT, "recv");
    if (!busy_reply)
        return real(fd, buf, len, flags);
    unsigned char msg[NLMSG_LENGTH(sizeof(struct nlmsgerr))] = { 0 };
    struct nlmsghdr *h = (void *)msg;
    h->nlmsg_len = sizeof msg;
    h->nlmsg_type = NLMSG_ERROR;
    h->nlmsg_seq = busy_seq;
    ((struct nlmsgerr *)NLMSG_DATA(h))->error = -busy_errno;
    memcpy(buf, msg, len < sizeof msg ? len : sizeof msg);
    if (!(flags & MSG_PEEK))
        busy_reply = 0;
    return sizeof msg;
}

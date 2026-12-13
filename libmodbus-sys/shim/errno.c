/*
 * libmodbus reports failures through the C runtime's `errno`. On Windows that is
 * not the same storage as GetLastError(), so it is read back through C compiled
 * against the same runtime as libmodbus itself.
 */
#include <errno.h>

#if defined(_WIN32)
#include <winsock2.h>
#ifndef ETIMEDOUT
#define ETIMEDOUT WSAETIMEDOUT
#endif
#ifndef ECONNRESET
#define ECONNRESET WSAECONNRESET
#endif
#endif

/*
 * Winsock calls report through WSAGetLastError() and leave errno untouched, and
 * libmodbus passes their failures on as they are. errno is cleared before each
 * call, so a zero errno after a failure means the socket layer failed.
 */
int modbust_errno(void)
{
#if defined(_WIN32)
    if (errno == 0) {
        int code = WSAGetLastError();
        return code == WSAETIMEDOUT ? ETIMEDOUT : code;
    }
#endif
    return errno;
}

void modbust_clear_error(void)
{
    errno = 0;
#if defined(_WIN32)
    WSASetLastError(0);
#endif
}

int modbust_etimedout(void) { return ETIMEDOUT; }

/*
 * Whether `code` means the socket is gone and the link must be reopened. This is
 * the set libmodbus itself reconnects on, plus the network errors that leave a
 * TCP connection unusable.
 */
int modbust_is_link_error(int code)
{
    if (code == EBADF || code == EPIPE || code == ECONNRESET) {
        return 1;
    }
#if defined(ECONNABORTED)
    if (code == ECONNABORTED) {
        return 1;
    }
#endif
#if defined(ENOTCONN)
    if (code == ENOTCONN) {
        return 1;
    }
#endif
#if defined(ENETDOWN)
    if (code == ENETDOWN) {
        return 1;
    }
#endif
#if defined(ENETRESET)
    if (code == ENETRESET) {
        return 1;
    }
#endif
#if defined(ENETUNREACH)
    if (code == ENETUNREACH) {
        return 1;
    }
#endif
#if defined(EHOSTUNREACH)
    if (code == EHOSTUNREACH) {
        return 1;
    }
#endif
#if defined(_WIN32)
    if (code == WSAECONNRESET || code == WSAECONNABORTED || code == WSAENOTCONN ||
        code == WSAENETRESET || code == WSAENETDOWN || code == WSAENETUNREACH ||
        code == WSAEHOSTUNREACH || code == WSAESHUTDOWN) {
        return 1;
    }
#endif
    return 0;
}

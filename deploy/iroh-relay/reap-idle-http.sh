#!/bin/sh
# Close plain-HTTP connections to the iroh relay that have been idle too long.
# Installed at /usr/local/bin/virtues-reap-idle-http, run every 10 minutes by
# reap-idle-http.timer.
#
# Why: iroh-relay before 1.5 never times out an idle connection on its
# plain-HTTP port (80). A client that sends a partial request and stops keeps
# its socket, and a file descriptor, until the relay restarts. Relay clients
# connect on 443, and port 80 only answers short requests such as captive-portal
# checks, so a port-80 connection idle for an hour is dead. iroh-relay 1.5 and
# later close these connections after 30 seconds, so there this finds none.
#
# IDLE_MS (default 3600000, one hour) is how long a connection may go without
# receiving data. Prints how many connections it closed.
set -eu
# A peer address such as [2001:db8::1]:80 is a glob pattern to the shell.
set -f
IDLE_MS="${IDLE_MS:-3600000}"

# List on its own line, so a failed listing fails the run. Inside a pipeline
# its exit status would be lost behind awk's.
listing=$(ss -Htnoi state established '( sport = :80 )')

# ss -o -i prints each socket on one line and its details (lastrcv, in ms) on the
# next. Collect the peer address of every socket idle longer than IDLE_MS.
peers=$(printf '%s\n' "$listing" | awk -v idle="$IDLE_MS" '
	/^[0-9]/ { peer = $4; next }
	{ if (match($0, /lastrcv:[0-9]+/)) { v = substr($0, RSTART + 8, RLENGTH - 8); if (v + 0 > idle) print peer } }')

n=0
for p in $peers; do
	# ss -K prints only the sockets it closed, and exits 0 with no output when
	# the socket is already gone, so count what it prints. It exits non-zero,
	# failing the run, when the kernel refuses (no CAP_NET_ADMIN).
	# ss prints an IPv6 peer as [addr]:port, which the dst filter accepts as
	# written. An IPv4 client of the relay's dual-stack listener is one too,
	# as [::ffff:a.b.c.d]:port. Search only the table that matches: the IPv4
	# table answers an IPv6 filter with "RTNETLINK answers: Invalid argument".
	case $p in
		\[*) family=-6 ;;
		*) family=-4 ;;
	esac
	closed=$(ss -HK "$family" state established "( sport = :80 and dst $p )")
	if [ -n "$closed" ]; then
		n=$((n + 1))
	fi
done
echo "closed $n idle port-80 connections (idle over ${IDLE_MS} ms)"

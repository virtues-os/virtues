#!/bin/sh
# Close plain-HTTP connections to the iroh relay that have been idle too long.
# Installed at /usr/local/bin/virtues-reap-idle-http, run every 10 minutes by
# reap-idle-http.timer.
#
# Why: iroh-relay never times out an idle connection on its plain-HTTP port (80).
# A client that sends a partial request and stops keeps its socket, and a file
# descriptor, until the relay restarts. Relay clients connect on 443, and port 80
# only answers short requests such as captive-portal checks, so a port-80
# connection idle for an hour is dead.
#
# IDLE_MS (default 3600000, one hour) is how long a connection may go without
# receiving data. Prints how many connections it closed.
set -eu
IDLE_MS="${IDLE_MS:-3600000}"

# ss -o -i prints each socket on one line and its details (lastrcv, in ms) on the
# next. Collect the peer address of every socket idle longer than IDLE_MS.
peers=$(ss -Htnoi state established '( sport = :80 )' | awk -v idle="$IDLE_MS" '
	/^[0-9]/ { peer = $4; next }
	{ if (match($0, /lastrcv:[0-9]+/)) { v = substr($0, RSTART + 8, RLENGTH - 8); if (v + 0 > idle) print peer } }')

n=0
for p in $peers; do
	# ss prints an IPv6 peer as [addr]:port, which the dst filter accepts as written.
	ss -K state established "( sport = :80 and dst $p )" > /dev/null && n=$((n + 1))
done
echo "closed $n idle port-80 connections (idle over ${IDLE_MS} ms)"

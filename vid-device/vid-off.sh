#!/bin/sh
# Name: vid: do not start by itself
# Author: vid
# DontUseFBInk
# For the library of Amazon's screens, in case vid itself cannot be used.
said=$(sh "${VID_US:-/mnt/us}/vid/vid-install.sh" off 2>&1 | tail -n 1)
eips -c
eips 2 20 "$said"
sleep 4

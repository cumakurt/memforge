# MemForge Kernel Acquisition — out-of-tree build
# Requires headers: apt install linux-headers-$(uname -r)
#
# Usage:
#   make              # builds memforge_kac.ko
#   make user         # builds mf_dump_cli
#   make clean

KVER  ?= $(shell uname -r)
KDIR  ?= /lib/modules/$(KVER)/build
PWD   := $(shell pwd)

obj-m += memforge_kac.o

CC ?= gcc
USER_CFLAGS := -O2 -Wall -Wextra -D_GNU_SOURCE

all: modules

modules:
	$(MAKE) -C $(KDIR) M=$(PWD) modules

user: mf_dump_cli

mf_dump_cli: mf_dump_cli.c
	$(CC) $(USER_CFLAGS) -o $@ $<

clean:
	$(MAKE) -C $(KDIR) M=$(PWD) clean
	rm -f mf_dump_cli

install-module: memforge_kac.ko
	sudo install -m 644 memforge_kac.ko /lib/modules/$(KVER)/extra/ 2>/dev/null || \
	sudo install -m 644 memforge_kac.ko /tmp/
	@echo "Run: sudo depmod -a  (optional); sudo modprobe memforge_kac"

.PHONY: all modules user clean install-module

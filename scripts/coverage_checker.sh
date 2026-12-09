#!/bin/bash

cargo llvm-cov --fail-under-lines 100 --fail-under-functions 100 --fail-under-regions 100  \
	--workspace --all-features
# All files of the tree that AXE uses, named by scripts/android/files.txt, and
# axe-licenses.tsv, which says where the build describes the license of each.
axe_files := $(shell cat device/anyos/axe/goal.txt 2>/dev/null)
axe_licenses := $(PRODUCT_OUT)/axe-licenses.tsv
axe_metadata := $(foreach f,$(axe_files),$(filter-out 0p,$(ALL_TARGETS.$(f).META_LIC)))
# What scripts/build_android_kit.py takes, to compile AXE's own libraries
axe_kit := $(SOONG_OUT_DIR)/ndk.timestamp \
    $(foreach l,libc libm libdl,$(call intermediates-dir-for,STATIC_LIBRARIES,$(l))/$(l).a)

$(axe_licenses): $(axe_metadata)
	$(hide) rm -f $@
	$(foreach f,$(axe_files),$(hide) echo '$(f)	$(ALL_TARGETS.$(f).META_LIC)' >> $@$(newline))

.PHONY: axe-files
axe-files: $(axe_files) $(axe_licenses) $(axe_kit)

# The parts of Android 14 that AXE needs, 64 bit only, everything from source.
MODULE_BUILD_FROM_SOURCE := true
$(call inherit-product, $(SRC_TARGET_DIR)/product/core_64_bit_only.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/product/mainline_system.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/product/window_extensions.mk)
PRODUCT_NAME := axe_x86_64
PRODUCT_DEVICE := axe
PRODUCT_BRAND := Android
PRODUCT_MODEL := Android on anyOS
PRODUCT_SHIPPING_API_LEVEL := 34
# Made by build.sh, the others lie beside it
PRODUCT_DEFAULT_DEV_CERTIFICATE := device/anyos/axe/keys/testkey
# anyOS has no userfaultfd, so the code made in advance has to fit the other memory management
PRODUCT_ENABLE_UFFD_GC := false
# Drawing with OpenGL ES through Vulkan, and the sound card whose other side is libaxe.so
PRODUCT_PACKAGES += libEGL_angle libGLESv1_CM_angle libGLESv2_angle \
    android.hardware.audio@7.1-impl.ranchu android.hardware.audio.legacy@7.1-impl.ranchu

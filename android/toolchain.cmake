# unicorn only figures out it's building for android if these are set
set(ANDROID_ABI $ENV{ANDROID_CHIP})
set(ANDROID_PLATFORM android-26)
include($ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake)

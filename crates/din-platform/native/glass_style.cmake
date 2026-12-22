# 由 build.rs 经 CMAKE_PROJECT_DKMaterial_INCLUDE 注入，不改动子模块本身。
# DKMaterial 1.3 的玻璃样式只有 C++ 接口，而 C 接口的会话表是 CAbiBridge.cpp 的内部变量，
# 因此用包含该文件的 glass_style_bridge.cpp 替换它，在同一编译单元里补一个 C 导出。
set(DIN_NATIVE_DIR "${CMAKE_CURRENT_LIST_DIR}")
function(din_add_glass_style_bridge)
  get_target_property(sources DKMaterial SOURCES)
  list(LENGTH sources before)
  list(FILTER sources EXCLUDE REGEX "adapters/CAbiBridge\\.cpp$")
  list(LENGTH sources after)
  if(before EQUAL after)
    message(FATAL_ERROR "DKMaterial 不再包含 adapters/CAbiBridge.cpp，请更新 glass_style.cmake")
  endif()
  set_property(TARGET DKMaterial PROPERTY SOURCES ${sources} "${DIN_NATIVE_DIR}/glass_style_bridge.cpp")
  target_include_directories(DKMaterial PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}")
endfunction()
cmake_language(DEFER CALL din_add_glass_style_bridge)

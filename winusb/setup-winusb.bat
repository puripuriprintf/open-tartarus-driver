@echo off
rem Switches the Tartarus Pro's D-pad/thumb button and wheel to Windows' built-in WinUSB driver, so tartarus_driver can remap them.
rem Asks for administrator rights, then runs setup-winusb.ps1 in a new window.
powershell -NoProfile -ExecutionPolicy Bypass -Command "Start-Process powershell -Verb RunAs -Wait -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-NoExit','-File','\"%~dp0setup-winusb.ps1\"'"

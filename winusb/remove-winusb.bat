@echo off
rem Undoes setup-winusb: Windows puts its normal keyboard/mouse drivers back.
rem Asks for administrator rights, then runs remove-winusb.ps1 in a new window.
powershell -NoProfile -ExecutionPolicy Bypass -Command "Start-Process powershell -Verb RunAs -Wait -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-NoExit','-File','\"%~dp0remove-winusb.ps1\"'"

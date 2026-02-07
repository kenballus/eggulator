.PHONY: all clean fmt

OBJCOPY := arm-none-eabi-objcopy
CC := arm-none-eabi-gcc
CFLAGS := -march=armv5t
LDFLAGS := -T layout.ld -static -nostdlib -ffreestanding

TARGET_ELF := test.elf
TARGET := test

all: $(TARGET)


$(TARGET_ELF): test.c
	$(CC) $^ $(LDFLAGS) -o $@

$(TARGET): $(TARGET_ELF)
	$(OBJCOPY) -O binary $^ $@

clean:
	rm -f $(TARGET_ELF) $(TARGET)

fmt:
	clang-format --style='{IndentWidth: 4}' -i *.c

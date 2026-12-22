"""仅在测试虚拟机内模拟 ELAN 的九个寄存器，通过内核 UHID 提供 hidraw。"""
import struct

registers = {
    0x101: 13, 0x103: 0x1300, 0x3A1: 0x337, 0x3A2: 160, 0x3A3: 128,
    0x3A4: 60, 0x3A9: 110, 0x3AA: 66, 0x3AB: 0x4747,
}

# 厂商自定义集合，Feature Report 13 包含四字节数据。
descriptor = bytes.fromhex("06 00 ff 09 01 a1 01 85 0d 09 01 15 00 26 ff 00 75 08 95 04 b1 02 c0")
UHID_GET_REPORT, UHID_GET_REPORT_REPLY, UHID_CREATE2 = 9, 10, 11
UHID_SET_REPORT, UHID_SET_REPORT_REPLY = 13, 14
address = 0x101
with open("/dev/uhid", "r+b", buffering=0) as device:
    device.write(struct.pack(
        "<I128s128xHHIIII", UHID_CREATE2, b"ELAN06A0:00 04F3:3231",
        len(descriptor), 0x18, 0x04F3, 0x3231, 1, 0,
    ) + descriptor)
    while True:
        event = device.read(8192)
        kind, request = struct.unpack_from("<II", event)
        if kind == UHID_SET_REPORT:
            size, report, command, value = struct.unpack_from("<HBHH", event, 10)
            assert size == 5 and report == 13
            if command == 0x305:
                address = value
            else:
                assert command in registers
                registers[command] = value
                print(f"写入 {command:#x} = {value:#x}", flush=True)
            device.write(struct.pack("<IIH", UHID_SET_REPORT_REPLY, request, 0))
        elif kind == UHID_GET_REPORT:
            device.write(struct.pack(
                "<IIHHBHH", UHID_GET_REPORT_REPLY, request, 0, 5, 13,
                address, registers[address],
            ))

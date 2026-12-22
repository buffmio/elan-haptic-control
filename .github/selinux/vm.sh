#!/bin/bash
set -euo pipefail
case "$1" in
  44) build=44-1.7; sha=28680fe5b371a5a82ebf43a31926e086a168e59949d03969c5093e7071f90b7f ;;
  45) build=45-1.4; sha=50bdc5e70f6a24f540932d15411c1c6ae9fcfa40fb990d876d83c5cc823b2ad0 ;;
  *) exit 1 ;;
esac
test -c /dev/kvm
sudo setfacl -m "u:$USER:rw" /dev/kvm
url="https://dl.fedoraproject.org/pub/fedora/linux/releases/$1/Cloud/x86_64/images"
curl -fsSL --max-time 160 --retry 2 "$url/Fedora-Cloud-Base-Generic-$build.x86_64.qcow2" -o disk.qcow2
echo "$sha  disk.qcow2" | sha256sum -c -
qemu-img resize disk.qcow2 18G
ssh-keygen -q -t ed25519 -N '' -f key
printf '#cloud-config\nssh_authorized_keys:\n  - %s\n' "$(cat key.pub)" > user-data
cloud-localds seed.img user-data
qemu-system-x86_64 -accel kvm -cpu host -m 4096 -smp 2 -display none -serial file:console.log \
  -drive file=disk.qcow2,if=virtio,format=qcow2 -drive file=seed.img,if=virtio,format=raw \
  -nic user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:2222-:22 &
vm=$!
trap 'kill "$vm" || true' EXIT
remote() {
  ssh -i key -o ConnectionAttempts=1 -p 2222 -o BatchMode=yes -o ConnectTimeout=5 -o StrictHostKeyChecking=accept-new \
    -o UserKnownHostsFile=./known_hosts fedora@127.0.0.1 "$@"
}
wait_vm() {
  for _ in {1..60}; do
    kill -0 "$vm" || { tail -80 console.log; exit 1; }
    if remote true 2>/dev/null; then remote 'cloud-init status --wait'; return; fi
    sleep 3
  done
  tail -80 console.log
  exit 1
}
wait_vm
tar -c app.rpm packaging/check-selinux.sh .github/selinux | remote 'tar -x'
remote 'sudo bash .github/selinux/guest.sh install'
remote 'sudo systemctl reboot' || true
sleep 12
wait_vm
remote 'sudo bash .github/selinux/guest.sh verify'


export default function BackgroundWatermark() {
  return (
    <div className="fixed bottom-6 right-6 pointer-events-none select-none z-40 opacity-[0.03] dark:opacity-[0.04]">
      <img 
        src="/background_filled.svg" 
        alt="" 
        className="w-32 h-32 md:w-48 md:h-48" 
        aria-hidden="true"
      />
    </div>
  );
}